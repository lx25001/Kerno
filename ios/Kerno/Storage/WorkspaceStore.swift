import Foundation
import UIKit

enum WorkspaceSortOrder: String, CaseIterable, Identifiable {
    case updatedDesc
    case nameAsc

    var id: String { rawValue }
    var label: String {
        switch self {
        case .updatedDesc: return "按修改时间"
        case .nameAsc: return "按文件名"
        }
    }
}

@MainActor
final class WorkspaceStore: ObservableObject {
    @Published var documents: [MarkdownDocument] = []
    @Published var folders: [String] = []
    @Published var trashedItems: [TrashedDocument] = []
    @Published var selectedDocID: UUID?
    @Published var sortOrder: WorkspaceSortOrder = .updatedDesc
    @Published var lastError: String?
    @Published var toastMessage: String?

    let rootURL: URL
    let trashURL: URL
    private let syncEngine: SyncEngine

    init(syncEngine: SyncEngine) {
        self.syncEngine = syncEngine
        let docsDir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        self.rootURL = docsDir.appendingPathComponent("KernoNotes", isDirectory: true)
        self.trashURL = rootURL.appendingPathComponent(".trash", isDirectory: true)
        try? FileManager.default.createDirectory(at: rootURL, withIntermediateDirectories: true)
        try? FileManager.default.createDirectory(at: trashURL, withIntermediateDirectories: true)
        loadAll()
        if documents.isEmpty {
            seedWelcomeNote()
        }
        selectedDocID = documents.first?.id
    }

    var selectedDocument: MarkdownDocument? {
        guard let id = selectedDocID else { return nil }
        return documents.first { $0.id == id }
    }

    var sortedDocuments: [MarkdownDocument] {
        switch sortOrder {
        case .updatedDesc:
            return documents.sorted { $0.updatedAt > $1.updatedAt }
        case .nameAsc:
            return documents.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
        }
    }

    func showToast(_ msg: String) {
        toastMessage = msg
        Task {
            try? await Task.sleep(nanoseconds: 2_400_000_000)
            if toastMessage == msg {
                toastMessage = nil
            }
        }
    }

    func loadAll() {
        let fm = FileManager.default
        let supported = Set(["md", "markdown", "mdown", "mkd", "txt", "mdx"])
        var loadedDocs: [MarkdownDocument] = []
        var loadedFolders: Set<String> = []
        let existingIDs = Dictionary(uniqueKeysWithValues: documents.map { ($0.relativePath, $0.id) })

        if let enumerator = fm.enumerator(
            at: rootURL,
            includingPropertiesForKeys: [.isDirectoryKey, .contentModificationDateKey, .isSymbolicLinkKey],
            options: [.skipsHiddenFiles]
        ) {
            for case let url as URL in enumerator {
                let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .contentModificationDateKey, .isSymbolicLinkKey])
                if values?.isSymbolicLink == true {
                    enumerator.skipDescendants()
                    continue
                }
                let rel = relativePath(for: url)
                if rel.isEmpty || rel.hasPrefix(".trash") || rel == "assets" || rel.hasPrefix("assets/") {
                    if values?.isDirectory == true { enumerator.skipDescendants() }
                    continue
                }
                if values?.isDirectory == true {
                    loadedFolders.insert(rel)
                    continue
                }
                guard supported.contains(url.pathExtension.lowercased()),
                      let text = try? String(contentsOf: url, encoding: .utf8) else {
                    continue
                }
                let mtime = values?.contentModificationDate ?? Date()
                loadedDocs.append(
                    MarkdownDocument(
                        id: existingIDs[rel] ?? UUID(),
                        title: url.lastPathComponent,
                        relativePath: rel,
                        content: text,
                        updatedAt: mtime
                    )
                )
            }
        }

        documents = loadedDocs.sorted { $0.updatedAt > $1.updatedAt }
        folders = loadedFolders.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        loadTrash()
    }

    func loadTrash() {
        let fm = FileManager.default
        guard let urls = try? fm.contentsOfDirectory(
            at: trashURL,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else {
            trashedItems = []
            return
        }
        trashedItems = urls.compactMap { url in
            let date = (try? url.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate ?? Date()
            return TrashedDocument(fileName: url.lastPathComponent, trashURL: url, deletedAt: date)
        }.sorted { $0.deletedAt > $1.deletedAt }
    }

    func createFolder(named rawName: String) {
        let clean = sanitizeSingleName(rawName)
        guard !clean.isEmpty else { return }
        let dirURL = rootURL.appendingPathComponent(clean, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)
            loadAll()
            showToast("已新建文件夹「\(clean)」")
        } catch {
            lastError = "新建文件夹失败: \(error.localizedDescription)"
        }
    }

    func createDocument(named rawName: String? = nil, inFolder folder: String = "") -> MarkdownDocument {
        let raw = rawName?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let base = sanitizeSingleName(raw.isEmpty ? "未命名-\(Int(Date().timeIntervalSince1970) % 10000)" : raw)
        let fileName = base.contains(".") ? base : "\(base).md"
        let rel = folder.isEmpty ? fileName : "\(folder)/\(fileName)"
        let titleHeading = (fileName as NSString).deletingPathExtension
        let doc = MarkdownDocument(
            id: UUID(),
            title: fileName,
            relativePath: rel,
            content: "# \(titleHeading)\n\n",
            updatedAt: Date()
        )
        documents.insert(doc, at: 0)
        selectedDocID = doc.id
        save(doc)
        return doc
    }

    func updateContent(for id: UUID, newContent: String) {
        guard let idx = documents.firstIndex(where: { $0.id == id }) else { return }
        documents[idx].content = newContent
        documents[idx].updatedAt = Date()
        save(documents[idx])
    }

    /// Renames a document and updates [[OldStem]] / [[dir/OldStem]] wikilinks across all workspace notes.
    func renameDocument(_ doc: MarkdownDocument, to rawNewName: String) {
        let cleaned = sanitizeSingleName(rawNewName)
        guard !cleaned.isEmpty else { return }
        let newFileName = cleaned.contains(".") ? cleaned : "\(cleaned).md"
        let newRel = doc.folderPath.isEmpty ? newFileName : "\(doc.folderPath)/\(newFileName)"
        guard newRel != doc.relativePath else { return }

        let oldURL = rootURL.appendingPathComponent(doc.relativePath)
        let newURL = rootURL.appendingPathComponent(newRel)
        if FileManager.default.fileExists(atPath: newURL.path) {
            lastError = "目标文件名已存在"
            showToast("目标文件名已存在")
            return
        }

        do {
            try FileManager.default.moveItem(at: oldURL, to: newURL)
            let oldStem = doc.stem
            let oldRelNoExt = doc.relativeNoExt
            let newStem = (newFileName as NSString).deletingPathExtension
            let newRelNoExt = (newRel as NSString).deletingPathExtension

            if let idx = documents.firstIndex(where: { $0.id == doc.id }) {
                documents[idx].title = newFileName
                documents[idx].relativePath = newRel
                documents[idx].updatedAt = Date()
            }

            let updatedCount = rewriteWikiLinks(
                oldStem: oldStem,
                newStem: newStem,
                oldRelNoExt: oldRelNoExt,
                newRelNoExt: newRelNoExt
            )
            syncEngine.recordLocalChange(kind: .renameFile, relativePath: newRel)
            showToast(updatedCount > 0 ? "已重命名并同步更新 \(updatedCount) 篇双链" : "已重命名为 \(newFileName)")
        } catch {
            lastError = "重命名失败: \(error.localizedDescription)"
        }
    }

    /// Moves a document to local `.trash/` instead of irreversible deletion.
    func deleteDocument(_ doc: MarkdownDocument) {
        let fileURL = rootURL.appendingPathComponent(doc.relativePath)
        let stamp = Int(Date().timeIntervalSince1970)
        let trashedName = "\(stamp)__\(doc.title)"
        let destURL = trashURL.appendingPathComponent(trashedName)
        do {
            if FileManager.default.fileExists(atPath: fileURL.path) {
                try FileManager.default.moveItem(at: fileURL, to: destURL)
            }
            documents.removeAll { $0.id == doc.id }
            if selectedDocID == doc.id {
                selectedDocID = documents.first?.id
            }
            syncEngine.recordLocalChange(kind: .deleteFile, relativePath: doc.relativePath)
            loadTrash()
            showToast("已移入最近删除")
        } catch {
            lastError = "删除失败: \(error.localizedDescription)"
        }
    }

    func restoreTrashed(_ item: TrashedDocument) {
        let originalName: String
        if let range = item.fileName.range(of: "__") {
            originalName = String(item.fileName[range.upperBound...])
        } else {
            originalName = item.fileName
        }
        var targetURL = rootURL.appendingPathComponent(originalName)
        if FileManager.default.fileExists(atPath: targetURL.path) {
            let stem = (originalName as NSString).deletingPathExtension
            let ext = (originalName as NSString).pathExtension
            targetURL = rootURL.appendingPathComponent("\(stem)-restored.\(ext.isEmpty ? "md" : ext)")
        }
        do {
            try FileManager.default.moveItem(at: item.trashURL, to: targetURL)
            loadAll()
            showToast("已恢复「\(targetURL.lastPathComponent)」")
        } catch {
            lastError = "恢复失败: \(error.localizedDescription)"
        }
    }

    func emptyTrash() {
        for item in trashedItems {
            try? FileManager.default.removeItem(at: item.trashURL)
        }
        loadTrash()
        showToast("已清空最近删除")
    }

    /// Saves a photo/image into `assets/` next to the document and returns Markdown relative path.
    func saveImageAsset(data: Data, ext: String = "jpg", for doc: MarkdownDocument) -> String? {
        let safeExt = ["png", "jpg", "jpeg", "webp", "gif"].contains(ext.lowercased()) ? ext.lowercased() : "jpg"
        let docDir = doc.folderPath.isEmpty
            ? rootURL
            : rootURL.appendingPathComponent(doc.folderPath, isDirectory: true)
        let assetsDir = docDir.appendingPathComponent("assets", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)
            let name = "image-\(Int(Date().timeIntervalSince1970 * 1000)).\(safeExt)"
            let outURL = assetsDir.appendingPathComponent(name)
            try data.write(to: outURL, options: [.atomic])
            let relAsset = doc.folderPath.isEmpty ? "assets/\(name)" : "\(doc.folderPath)/assets/\(name)"
            syncEngine.recordLocalChange(kind: .upsertAsset, relativePath: relAsset)
            return "assets/\(name)"
        } catch {
            lastError = "保存图片失败: \(error.localizedDescription)"
            return nil
        }
    }

    func resolveLocalImageURL(_ rawSrc: String, for doc: MarkdownDocument) -> URL? {
        let clean = rawSrc.trimmingCharacters(in: .whitespacesAndNewlines)
        if clean.hasPrefix("http://") || clean.hasPrefix("https://") { return nil }
        let baseDir = doc.folderPath.isEmpty
            ? rootURL
            : rootURL.appendingPathComponent(doc.folderPath, isDirectory: true)
        let candidate = baseDir.appendingPathComponent(clean).standardizedFileURL
        guard candidate.path.hasPrefix(rootURL.standardizedFileURL.path),
              FileManager.default.fileExists(atPath: candidate.path) else {
            return nil
        }
        return candidate
    }

    /// Imports an external .md/.txt file opened from iOS Files.app, AirDrop, or Share Sheet.
    func importExternalURL(_ url: URL) {
        let accessing = url.startAccessingSecurityScopedResource()
        defer { if accessing { url.stopAccessingSecurityScopedResource() } }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            showToast("无法读取外部文件（仅支持 UTF-8 Markdown / 文本）")
            return
        }
        let name = sanitizeSingleName(url.lastPathComponent)
        let doc = createDocument(named: name)
        updateContent(for: doc.id, newContent: text)
        showToast("已导入「\(doc.title)」")
    }

    /// Computes all workspace backlinks pointing to `doc`.
    func backlinks(for doc: MarkdownDocument) -> [BacklinkItem] {
        let targetStem = doc.stem.lowercased()
        let targetName = doc.title.lowercased()
        let targetRelNoExt = doc.relativeNoExt.lowercased()
        var results: [BacklinkItem] = []

        for other in documents where other.id != doc.id {
            for (line, linkTarget, snippet) in MarkdownDocument.extractWikiLinksWithLines(from: other.content) {
                let norm = linkTarget.replacingOccurrences(of: "\\", with: "/").lowercased()
                if norm == targetStem || norm == targetName || norm == targetRelNoExt || norm == "\(targetRelNoExt).md" {
                    results.append(
                        BacklinkItem(
                            sourceDocID: other.id,
                            sourceTitle: other.title,
                            line: line,
                            snippet: snippet
                        )
                    )
                }
            }
        }
        return results
    }

    /// Ranked multi-term full-text search matching desktop `knowledge.rs` scoring.
    func rankedSearch(_ query: String, limit: Int = 60) -> [SearchHit] {
        let tokens = query
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: { $0.isWhitespace })
            .map(String.init)
        guard !tokens.isEmpty else { return [] }

        var hits: [SearchHit] = []
        for doc in documents {
            let titleLower = doc.title.lowercased()
            let titleBonus = tokens.allSatisfy { titleLower.contains($0) } ? 30 : 0
            var docHits = 0

            for (idx, rawLine) in doc.content.components(separatedBy: .newlines).enumerated() {
                let lower = rawLine.lowercased()
                if tokens.allSatisfy({ lower.contains($0) }) {
                    let headingBonus = rawLine.trimmingCharacters(in: .whitespaces).hasPrefix("#") ? 15 : 0
                    hits.append(
                        SearchHit(
                            docID: doc.id,
                            title: doc.title,
                            relativePath: doc.relativePath,
                            line: idx + 1,
                            snippet: String(rawLine.trimmingCharacters(in: .whitespaces).prefix(110)),
                            score: 10 + titleBonus + headingBonus
                        )
                    )
                    docHits += 1
                    if docHits >= 4 { break }
                }
            }
            if docHits == 0 && titleBonus > 0 {
                hits.append(
                    SearchHit(
                        docID: doc.id,
                        title: doc.title,
                        relativePath: doc.relativePath,
                        line: 1,
                        snippet: "文件名匹配",
                        score: titleBonus
                    )
                )
            }
        }
        return hits.sorted { $0.score > $1.score }.prefix(limit).map { $0 }
    }

    func openOrCreateWikiLink(_ target: String) {
        let key = target.replacingOccurrences(of: "\\", with: "/").lowercased()
        if let existing = documents.first(where: {
            $0.title.lowercased() == key
                || $0.stem.lowercased() == key
                || $0.relativeNoExt.lowercased() == key
                || $0.relativePath.lowercased() == key
        }) {
            selectedDocID = existing.id
            return
        }
        _ = createDocument(named: target)
        showToast("已新建双链笔记「\(target)」")
    }

    func saveConflictCopy(for doc: MarkdownDocument, remoteContent: String) {
        let stamp = Int(Date().timeIntervalSince1970)
        let device = UIDevice.current.name.replacingOccurrences(of: " ", with: "-")
        let conflictName = "\(doc.stem).conflict.\(device).\(stamp).md"
        let copy = createDocument(named: conflictName, inFolder: doc.folderPath)
        updateContent(for: copy.id, newContent: remoteContent)
        showToast("已生成冲突副本「\(copy.title)」")
    }

    private func rewriteWikiLinks(oldStem: String, newStem: String, oldRelNoExt: String, newRelNoExt: String) -> Int {
        let oldStemL = oldStem.lowercased()
        let oldRelL = oldRelNoExt.lowercased()
        var updatedFiles = 0

        for idx in documents.indices {
            var inFence = false
            var changed = false
            let lines = documents[idx].content.components(separatedBy: .newlines)
            var outLines: [String] = []
            outLines.reserveCapacity(lines.count)

            for line in lines {
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                    inFence.toggle()
                    outLines.append(line)
                    continue
                }
                if inFence {
                    outLines.append(line)
                    continue
                }
                var updated = line
                let pattern = /\[\[([^\]|\n]+)(\|[^\]\n]+)?\]\]/
                let matches = Array(updated.matches(of: pattern))
                for m in matches.reversed() {
                    let rawTarget = String(m.output.1).trimmingCharacters(in: .whitespaces)
                    let alias = m.output.2.map(String.init) ?? ""
                    let norm = rawTarget.replacingOccurrences(of: "\\", with: "/").lowercased()
                    if norm == oldStemL || norm == "\(oldStemL).md" {
                        updated.replaceSubrange(m.range, with: "[[\(newStem)\(alias)]]")
                        changed = true
                    } else if norm == oldRelL || norm == "\(oldRelL).md" {
                        updated.replaceSubrange(m.range, with: "[[\(newRelNoExt)\(alias)]]")
                        changed = true
                    }
                }
                outLines.append(updated)
            }

            if changed {
                documents[idx].content = outLines.joined(separator: "\n")
                documents[idx].updatedAt = Date()
                save(documents[idx])
                updatedFiles += 1
            }
        }
        return updatedFiles
    }

    private func save(_ doc: MarkdownDocument) {
        let fileURL = rootURL.appendingPathComponent(doc.relativePath)
        do {
            try FileManager.default.createDirectory(
                at: fileURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            try Data(doc.content.utf8).write(to: fileURL, options: [.atomic])
            lastError = nil
            syncEngine.recordLocalChange(
                kind: .upsertFile,
                relativePath: doc.relativePath,
                content: doc.content
            )
        } catch {
            lastError = "保存失败: \(error.localizedDescription)"
        }
    }

    private func relativePath(for url: URL) -> String {
        let rootPath = rootURL.standardizedFileURL.path
        let fullPath = url.standardizedFileURL.path
        guard fullPath.hasPrefix(rootPath) else { return url.lastPathComponent }
        var rel = String(fullPath.dropFirst(rootPath.count))
        while rel.hasPrefix("/") { rel.removeFirst() }
        return rel
    }

    private func sanitizeSingleName(_ raw: String) -> String {
        raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "/", with: "-")
            .replacingOccurrences(of: "\\", with: "-")
            .replacingOccurrences(of: "..", with: "")
    }

    private func seedWelcomeNote() {
        let welcome = MarkdownDocument(
            id: UUID(),
            title: "欢迎使用 Kerno.md",
            relativePath: "欢迎使用 Kerno.md",
            content: """
            # 欢迎使用 Kerno iOS

            **Kerno** 延续桌面端的极简暖白纸面与深炭黑美学，所有笔记以 **100% 本地纯 Markdown** 存储在设备中。

            ---

            ## 核心能力

            - [x] **同风格极简主题**：浅色纸面 / 深炭黑 / 跟随系统，支持无衬线、书卷衬线与等宽排版
            - [x] **富文本预览与交互**：支持表格、代码块复制、公式块、本地图片与直接点击勾选任务项
            - [x] **文件夹与知识库**：支持子文件夹、重命名联动双链、反向链接、相关性全文搜索与最近删除恢复
            - [x] **导出与系统集成**：一键导出独立 HTML / PDF 打印，支持从「文件」App 打开 `.md`
            - [x] **预埋同步服务**：内置 `SyncProvider` 协议与持久化 Outbox 队列，后续可直接接入同步后端

            ## 表格与代码预览

            | 特性 | Kerno iOS | 说明 |
            | :--- | :---: | ---: |
            | 本地纯文本 | 支持 | 原子写盘 |
            | 双向链接 | 支持 | 出链 + 反链 |
            | 同步接口 | 已预埋 | Local-First |

            ```swift
            // Kerno 同步接口预埋
            protocol SyncProvider: Sendable {
                func fetchRemoteChanges(cursor: String?) async throws -> RemoteChangeBatch
            }
            ```

            $$
            E = mc^2
            $$

            点击右上角「大纲与双链」或直接在预览中点击 [[移动端路线图]] 体验双链跳转。
            """,
            updatedAt: Date()
        )
        documents = [welcome]
        save(welcome)
    }
}
