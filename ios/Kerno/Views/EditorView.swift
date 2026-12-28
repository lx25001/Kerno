import PhotosUI
import SwiftUI
import UIKit

struct EditorView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.undoManager) private var undoManager

    let doc: MarkdownDocument
    let fontStyle: KernoFontStyle
    let fontSize: CGFloat

    @State private var text: String = ""
    @State private var isPreviewMode = false
    @State private var focusMode = false
    @State private var showInspector = false
    @State private var showFindBar = false
    @State private var findQuery = ""
    @State private var replaceQuery = ""
    @State private var showRenameAlert = false
    @State private var renameDraft = ""
    @State private var selectedPhoto: PhotosPickerItem?
    @State private var exportHTMLURL: URL?

    private var palette: KernoPalette {
        KernoPalette.forScheme(colorScheme)
    }

    private var findMatchCount: Int {
        guard !findQuery.isEmpty else { return 0 }
        return text.lowercased().components(separatedBy: findQuery.lowercased()).count - 1
    }

    var body: some View {
        VStack(spacing: 0) {
            if showFindBar {
                findReplaceBar
                Divider().overlay(palette.border)
            }

            if isPreviewMode {
                MarkdownPreviewView(
                    doc: doc,
                    content: text,
                    fontStyle: fontStyle,
                    fontSize: fontSize,
                    onToggleTask: toggleTaskLine,
                    onTapWikiLink: { target in
                        store.openOrCreateWikiLink(target)
                    }
                )
            } else {
                TextEditor(text: $text)
                    .font(fontStyle.font(size: fontSize))
                    .foregroundStyle(palette.foreground)
                    .scrollContentBackground(.hidden)
                    .padding(.horizontal, focusMode ? 24 : 18)
                    .padding(.top, 12)
                    .background(palette.background)
                    .onChange(of: text) { _, newValue in
                        if newValue != doc.content {
                            store.updateContent(for: doc.id, newContent: newValue)
                        }
                    }
            }

            if !focusMode {
                Divider().overlay(palette.border)
                HStack(spacing: 12) {
                    Text("\(doc.stats.words) 字")
                    Text("\(doc.stats.lines) 行")
                    Text("约 \(doc.stats.readingMinutes) 分钟")
                    Spacer()
                    if let err = store.lastError {
                        Text(err)
                            .foregroundStyle(.red)
                            .lineLimit(1)
                    }
                }
                .font(.caption)
                .foregroundStyle(palette.muted)
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(palette.sidebar)
            }
        }
        .background(palette.background)
        .navigationTitle(doc.title)
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            text = doc.content
        }
        .onChange(of: doc.id) { _, _ in
            text = doc.content
        }
        .onChange(of: selectedPhoto) { _, item in
            guard let item else { return }
            Task {
                if let data = try? await item.loadTransferable(type: Data.self),
                   let rel = store.saveImageAsset(data: data, ext: "jpg", for: doc) {
                    text.append("\n![image](\(rel))\n")
                    UINotificationFeedbackGenerator().notificationOccurred(.success)
                    store.showToast("图片已保存至 assets/")
                }
                selectedPhoto = nil
            }
        }
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    withAnimation(.easeInOut(duration: 0.16)) {
                        isPreviewMode.toggle()
                    }
                } label: {
                    Image(systemName: isPreviewMode ? "pencil" : "eye")
                }
                .accessibilityLabel(isPreviewMode ? "编辑模式" : "预览模式")

                Button {
                    showInspector = true
                } label: {
                    Image(systemName: "list.bullet.indent")
                }
                .accessibilityLabel("大纲与双向链接")

                Menu {
                    Button {
                        renameDraft = doc.title
                        showRenameAlert = true
                    } label: {
                        Label("重命名（自动同步双链）", systemImage: "pencil")
                    }

                    Button {
                        withAnimation { showFindBar.toggle() }
                    } label: {
                        Label(showFindBar ? "关闭查找替换" : "查找与替换", systemImage: "magnifyingglass")
                    }

                    Button {
                        withAnimation { focusMode.toggle() }
                    } label: {
                        Label(focusMode ? "退出专注模式" : "专注模式", systemImage: "viewfinder")
                    }

                    Divider()

                    Button {
                        ExportService.printPDF(title: doc.title, markdown: text)
                    } label: {
                        Label("打印 / 导出 PDF", systemImage: "printer")
                    }

                    if let htmlURL = ExportService.writeTempHTML(
                        title: doc.title,
                        markdown: text,
                        dark: colorScheme == .dark
                    ) {
                        ShareLink(item: htmlURL) {
                            Label("分享独立 HTML", systemImage: "safari")
                        }
                    }

                    ShareLink(item: text, subject: Text(doc.title)) {
                        Label("分享 Markdown 原文", systemImage: "square.and.arrow.up")
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                }
            }

            ToolbarItemGroup(placement: .keyboard) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 14) {
                        Button {
                            undoManager?.undo()
                        } label: {
                            Image(systemName: "arrow.uturn.backward")
                        }
                        Button {
                            undoManager?.redo()
                        } label: {
                            Image(systemName: "arrow.uturn.forward")
                        }
                        toolbarChip("# 标题") { appendSnippet("\n## ") }
                        toolbarChip("B") { appendSnippet("**粗体**") }
                        toolbarChip("I") { appendSnippet("*斜体*") }
                        toolbarChip("任务") { appendSnippet("\n- [ ] ") }
                        toolbarChip("表格") {
                            appendSnippet("\n| 列 1 | 列 2 |\n| :--- | ---: |\n| 内容 | 内容 |\n")
                        }
                        toolbarChip("[[双链]]") { appendSnippet("[[笔记名]]") }
                        toolbarChip("公式") { appendSnippet("\n$$\nE = mc^2\n$$\n") }
                        toolbarChip("代码") { appendSnippet("`code`") }
                        PhotosPicker(selection: $selectedPhoto, matching: .images) {
                            Image(systemName: "photo")
                        }
                    }
                    .foregroundStyle(palette.foreground)
                }
                Button {
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                } label: {
                    Image(systemName: "keyboard.chevron.compact.down")
                }
            }
        }
        .alert("重命名文档", isPresented: $showRenameAlert) {
            TextField("文件名", text: $renameDraft)
            Button("取消", role: .cancel) {}
            Button("确定") {
                store.renameDocument(doc, to: renameDraft)
            }
        } message: {
            Text("重命名后会自动同步更新工作区内指向该文档的 [[双链]]。")
        }
        .sheet(isPresented: $showInspector) {
            inspectorSheet
                .presentationDetents([.medium, .large])
        }
    }

    private var findReplaceBar: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                TextField("查找…", text: $findQuery)
                    .textFieldStyle(.roundedBorder)
                    .font(.subheadline)
                Text("\(findMatchCount) 处")
                    .font(.caption)
                    .foregroundStyle(palette.muted)
                Button {
                    withAnimation { showFindBar = false }
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(palette.muted)
                }
            }
            HStack(spacing: 8) {
                TextField("替换为…", text: $replaceQuery)
                    .textFieldStyle(.roundedBorder)
                    .font(.subheadline)
                Button("全部替换") {
                    guard !findQuery.isEmpty else { return }
                    text = text.replacingOccurrences(of: findQuery, with: replaceQuery)
                    UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                    store.showToast("已完成替换")
                }
                .font(.caption.weight(.medium))
                .buttonStyle(.borderedProminent)
                .tint(palette.accent)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(palette.sidebar)
    }

    private func toggleTaskLine(_ lineIndex: Int) {
        var lines = text.components(separatedBy: .newlines)
        guard lines.indices.contains(lineIndex) else { return }
        let line = lines[lineIndex]
        if let range = line.range(of: "- [ ] ") {
            lines[lineIndex] = line.replacingCharacters(in: range, with: "- [x] ")
        } else if let range = line.range(of: "- [x] ") {
            lines[lineIndex] = line.replacingCharacters(in: range, with: "- [ ] ")
        } else if let range = line.range(of: "- [X] ") {
            lines[lineIndex] = line.replacingCharacters(in: range, with: "- [ ] ")
        }
        text = lines.joined(separator: "\n")
    }

    private func toolbarChip(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(palette.foreground)
    }

    private func appendSnippet(_ snippet: String) {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        text.append(snippet)
    }

    private var inspectorSheet: some View {
        let incoming = store.backlinks(for: doc)
        return NavigationStack {
            List {
                Section("文档大纲 (\(doc.headings.count))") {
                    if doc.headings.isEmpty {
                        Text("输入 # 创建标题大纲")
                            .foregroundStyle(palette.muted)
                    } else {
                        ForEach(doc.headings) { h in
                            HStack {
                                Text(h.text)
                                    .padding(.leading, CGFloat((h.level - 1) * 12))
                                Spacer()
                                Text("L\(h.line)")
                                    .font(.caption)
                                    .foregroundStyle(palette.muted)
                            }
                        }
                    }
                }

                Section("出链 [[双链]] (\(doc.outgoingWikiLinks.count))") {
                    if doc.outgoingWikiLinks.isEmpty {
                        Text("在正文中输入 [[笔记名]] 创建双向链接")
                            .foregroundStyle(palette.muted)
                    } else {
                        ForEach(doc.outgoingWikiLinks, id: \.self) { target in
                            Button {
                                showInspector = false
                                store.openOrCreateWikiLink(target)
                            } label: {
                                HStack {
                                    Image(systemName: "arrow.up.right.square")
                                        .foregroundStyle(palette.accent)
                                    Text(target)
                                        .foregroundStyle(palette.foreground)
                                    Spacer()
                                    Text("打开 / 新建")
                                        .font(.caption)
                                        .foregroundStyle(palette.muted)
                                }
                            }
                        }
                    }
                }

                Section("反向链接 (\(incoming.count))") {
                    if incoming.isEmpty {
                        Text("暂无其他笔记链接到当前文档")
                            .foregroundStyle(palette.muted)
                    } else {
                        ForEach(incoming) { bl in
                            Button {
                                showInspector = false
                                store.selectedDocID = bl.sourceDocID
                            } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Image(systemName: "arrow.down.left.square")
                                            .foregroundStyle(palette.accent)
                                        Text(bl.sourceTitle)
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(palette.foreground)
                                        Spacer()
                                        Text("L\(bl.line)")
                                            .font(.caption)
                                            .foregroundStyle(palette.muted)
                                    }
                                    Text(bl.snippet)
                                        .font(.caption)
                                        .foregroundStyle(palette.muted)
                                        .lineLimit(2)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("大纲与双向链接")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("完成") { showInspector = false }
                }
            }
        }
    }
}
