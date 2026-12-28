import SwiftUI
import UIKit

private enum PreviewBlock: Identifiable {
    case heading(id: Int, level: Int, text: String)
    case code(id: Int, language: String, content: String)
    case mathBlock(id: Int, formula: String)
    case table(id: Int, headers: [String], alignments: [HorizontalAlignment], rows: [[String]])
    case blockquote(id: Int, text: String)
    case task(id: Int, lineIndex: Int, checked: Bool, text: String)
    case image(id: Int, alt: String, src: String)
    case hr(id: Int)
    case paragraph(id: Int, text: String)

    var id: Int {
        switch self {
        case .heading(let id, _, _),
             .code(let id, _, _),
             .mathBlock(let id, _),
             .table(let id, _, _, _),
             .blockquote(let id, _),
             .task(let id, _, _, _),
             .image(let id, _, _),
             .hr(let id),
             .paragraph(let id, _):
            return id
        }
    }
}

struct MarkdownPreviewView: View {
    @EnvironmentObject private var store: WorkspaceStore
    @Environment(\.colorScheme) private var colorScheme

    let doc: MarkdownDocument
    let content: String
    let fontStyle: KernoFontStyle
    let fontSize: CGFloat
    let onToggleTask: (Int) -> Void
    let onTapWikiLink: (String) -> Void

    @State private var copiedBlockID: Int?

    private var palette: KernoPalette {
        KernoPalette.forScheme(colorScheme)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(parseBlocks(content)) { block in
                    renderBlock(block)
                }
            }
            .frame(maxWidth: 740, alignment: .leading)
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
        }
        .frame(maxWidth: .infinity)
        .background(palette.background)
    }

    @ViewBuilder
    private func renderBlock(_ block: PreviewBlock) -> some View {
        switch block {
        case .heading(_, let level, let text):
            VStack(alignment: .leading, spacing: 6) {
                Text(text)
                    .font(fontStyle.font(size: headingSize(level), weight: level <= 2 ? .bold : .semibold))
                    .foregroundStyle(palette.foreground)
                if level == 1 {
                    Divider().overlay(palette.border)
                }
            }
            .padding(.top, level == 1 ? 8 : 4)

        case .code(let id, let lang, let code):
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Text(lang.isEmpty ? "code" : lang)
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(palette.muted)
                    Spacer()
                    Button {
                        UIPasteboard.general.string = code
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        copiedBlockID = id
                        Task {
                            try? await Task.sleep(nanoseconds: 1_500_000_000)
                            if copiedBlockID == id { copiedBlockID = nil }
                        }
                    } label: {
                        Label(copiedBlockID == id ? "已复制" : "复制", systemImage: copiedBlockID == id ? "checkmark" : "doc.on.doc")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(copiedBlockID == id ? palette.accent : palette.muted)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(palette.border.opacity(0.35))

                ScrollView(.horizontal, showsIndicators: false) {
                    Text(code)
                        .font(.system(size: max(12, fontSize - 2), design: .monospaced))
                        .foregroundStyle(palette.foreground)
                        .textSelection(.enabled)
                        .padding(12)
                }
            }
            .background(palette.codeBackground)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(palette.border, lineWidth: 0.75)
            )

        case .mathBlock(_, let formula):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(formula)
                    .font(.system(size: fontSize + 1, weight: .regular, design: .serif))
                    .italic()
                    .foregroundStyle(palette.foreground)
                    .padding(.vertical, 12)
                    .padding(.horizontal, 16)
                    .frame(maxWidth: .infinity)
            }
            .background(palette.codeBackground.opacity(0.65))
            .clipShape(RoundedRectangle(cornerRadius: 8))

        case .table(_, let headers, let alignments, let rows):
            ScrollView(.horizontal, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 0) {
                        ForEach(Array(headers.enumerated()), id: \.offset) { idx, h in
                            Text(h)
                                .font(fontStyle.font(size: fontSize - 1, weight: .semibold))
                                .foregroundStyle(palette.foreground)
                                .frame(minWidth: 96, maxWidth: .infinity, alignment: Alignment(horizontal: alignments[safe: idx] ?? .leading, vertical: .center))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 8)
                        }
                    }
                    .background(palette.codeBackground)

                    ForEach(Array(rows.enumerated()), id: \.offset) { rIdx, row in
                        Divider().overlay(palette.border)
                        HStack(spacing: 0) {
                            ForEach(Array(headers.indices), id: \.self) { cIdx in
                                inlineMarkdown(row[safe: cIdx] ?? "")
                                    .frame(minWidth: 96, maxWidth: .infinity, alignment: Alignment(horizontal: alignments[safe: cIdx] ?? .leading, vertical: .center))
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 8)
                            }
                        }
                        .background(rIdx % 2 == 1 ? palette.codeBackground.opacity(0.35) : .clear)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                    RoundedRectangle(cornerRadius: 8)
                        .stroke(palette.border, lineWidth: 0.75)
                )
            }

        case .blockquote(_, let text):
            HStack(spacing: 10) {
                Rectangle()
                    .fill(palette.accent)
                    .frame(width: 3)
                inlineMarkdown(text)
                    .foregroundStyle(palette.muted)
            }
            .padding(.vertical, 2)

        case .task(_, let lineIndex, let checked, let text):
            Button {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                onToggleTask(lineIndex)
            } label: {
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: checked ? "checkmark.square.fill" : "square")
                        .font(.system(size: fontSize))
                        .foregroundStyle(checked ? palette.accent : palette.muted)
                    inlineMarkdown(text)
                        .strikethrough(checked)
                        .foregroundStyle(checked ? palette.muted : palette.foreground)
                        .multilineTextAlignment(.leading)
                }
            }
            .buttonStyle(.plain)

        case .image(_, let alt, let src):
            VStack(alignment: .leading, spacing: 6) {
                if let localURL = store.resolveLocalImageURL(src, for: doc),
                   let uiImg = UIImage(contentsOfFile: localURL.path) {
                    Image(uiImage: uiImg)
                        .resizable()
                        .scaledToFit()
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                } else if let remoteURL = URL(string: src), src.hasPrefix("http") {
                    AsyncImage(url: remoteURL) { img in
                        img.resizable().scaledToFit().clipShape(RoundedRectangle(cornerRadius: 8))
                    } placeholder: {
                        ProgressView().frame(height: 120)
                    }
                } else {
                    Label("图片未找到: \(src)", systemImage: "photo")
                        .font(.caption)
                        .foregroundStyle(palette.muted)
                }
                if !alt.isEmpty && alt != "image" {
                    Text(alt)
                        .font(.caption)
                        .foregroundStyle(palette.muted)
                }
            }

        case .hr:
            Divider().overlay(palette.border).padding(.vertical, 6)

        case .paragraph(_, let text):
            let links = MarkdownDocument.extractWikiLinksWithLines(from: text)
            VStack(alignment: .leading, spacing: 6) {
                inlineMarkdown(text)
                if !links.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(links, id: \.1) { _, target, _ in
                                Button {
                                    onTapWikiLink(target)
                                } label: {
                                    HStack(spacing: 4) {
                                        Image(systemName: "link")
                                        Text(target)
                                    }
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(palette.accent)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(palette.accent.opacity(0.12))
                                    .clipShape(Capsule())
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }
        }
    }

    private func headingSize(_ level: Int) -> CGFloat {
        switch level {
        case 1: return fontSize * 1.65
        case 2: return fontSize * 1.35
        case 3: return fontSize * 1.15
        default: return fontSize * 1.05
        }
    }

    private func inlineMarkdown(_ text: String) -> Text {
        if let attributed = try? AttributedString(markdown: text) {
            return Text(attributed)
                .font(fontStyle.font(size: fontSize))
                .foregroundStyle(palette.foreground)
        }
        return Text(text)
            .font(fontStyle.font(size: fontSize))
            .foregroundStyle(palette.foreground)
    }

    private func parseBlocks(_ md: String) -> [PreviewBlock] {
        let lines = md.components(separatedBy: .newlines)
        var blocks: [PreviewBlock] = []
        var i = 0
        var nextID = 0

        while i < lines.count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if trimmed.isEmpty {
                i += 1
                continue
            }

            // Fenced code block
            if trimmed.hasPrefix("```") {
                let lang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                i += 1
                var codeLines: [String] = []
                while i < lines.count && !lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                    codeLines.append(lines[i])
                    i += 1
                }
                blocks.append(.code(id: nextID, language: lang, content: codeLines.joined(separator: "\n")))
                nextID += 1
                i += 1
                continue
            }

            // Display math block ($$...$$)
            if trimmed == "$$" {
                i += 1
                var mathLines: [String] = []
                while i < lines.count && lines[i].trimmingCharacters(in: .whitespaces) != "$$" {
                    mathLines.append(lines[i])
                    i += 1
                }
                blocks.append(.mathBlock(id: nextID, formula: mathLines.joined(separator: "\n")))
                nextID += 1
                i += 1
                continue
            }
            if trimmed.hasPrefix("$$") && trimmed.hasSuffix("$$") && trimmed.count > 4 {
                let inner = String(trimmed.dropFirst(2).dropLast(2)).trimmingCharacters(in: .whitespaces)
                blocks.append(.mathBlock(id: nextID, formula: inner))
                nextID += 1
                i += 1
                continue
            }

            // GFM Table
            if trimmed.hasPrefix("|") && i + 1 < lines.count {
                let sepTrimmed = lines[i + 1].trimmingCharacters(in: .whitespaces)
                if sepTrimmed.hasPrefix("|") && sepTrimmed.contains("-") {
                    let headers = splitTableRow(trimmed)
                    let aligns = splitTableRow(sepTrimmed).map { cell -> HorizontalAlignment in
                        if cell.hasPrefix(":") && cell.hasSuffix(":") { return .center }
                        if cell.hasSuffix(":") { return .trailing }
                        return .leading
                    }
                    i += 2
                    var rows: [[String]] = []
                    while i < lines.count && lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("|") {
                        rows.append(splitTableRow(lines[i]))
                        i += 1
                    }
                    blocks.append(.table(id: nextID, headers: headers, alignments: aligns, rows: rows))
                    nextID += 1
                    continue
                }
            }

            // Image ![alt](src)
            if let imgMatch = trimmed.firstMatch(of: /^!\[([^\]]*)\]\(([^)\s]+)\)$/) {
                blocks.append(.image(id: nextID, alt: String(imgMatch.output.1), src: String(imgMatch.output.2)))
                nextID += 1
                i += 1
                continue
            }

            // Horizontal rule
            if trimmed == "---" || trimmed == "***" {
                blocks.append(.hr(id: nextID))
                nextID += 1
                i += 1
                continue
            }

            // Headings
            var hLevel = 0
            for ch in trimmed {
                if ch == "#" { hLevel += 1 } else { break }
            }
            if (1...6).contains(hLevel), trimmed.dropFirst(hLevel).first == " " {
                let title = String(trimmed.dropFirst(hLevel + 1)).trimmingCharacters(in: .whitespaces)
                blocks.append(.heading(id: nextID, level: hLevel, text: title))
                nextID += 1
                i += 1
                continue
            }

            // Task list item
            if trimmed.hasPrefix("- [x] ") || trimmed.hasPrefix("- [X] ") {
                blocks.append(.task(id: nextID, lineIndex: i, checked: true, text: String(trimmed.dropFirst(6))))
                nextID += 1
                i += 1
                continue
            }
            if trimmed.hasPrefix("- [ ] ") {
                blocks.append(.task(id: nextID, lineIndex: i, checked: false, text: String(trimmed.dropFirst(6))))
                nextID += 1
                i += 1
                continue
            }

            // Blockquote
            if trimmed.hasPrefix("> ") {
                blocks.append(.blockquote(id: nextID, text: String(trimmed.dropFirst(2))))
                nextID += 1
                i += 1
                continue
            }

            blocks.append(.paragraph(id: nextID, text: line))
            nextID += 1
            i += 1
        }
        return blocks
    }

    private func splitTableRow(_ line: String) -> [String] {
        var s = line.trimmingCharacters(in: .whitespaces)
        if s.hasPrefix("|") { s.removeFirst() }
        if s.hasSuffix("|") { s.removeLast() }
        return s.components(separatedBy: "|").map { $0.trimmingCharacters(in: .whitespaces) }
    }
}

private extension Array {
    subscript(safe idx: Int) -> Element? {
        indices.contains(idx) ? self[idx] : nil
    }
}
