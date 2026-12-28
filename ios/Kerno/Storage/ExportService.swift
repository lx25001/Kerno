import Foundation
import UIKit

enum ExportService {
    /// Generates standalone HTML matching desktop Kerno's warm-paper / dark-charcoal typography.
    static func standaloneHTML(title: String, markdown: String, dark: Bool) -> String {
        let safeTitle = escapeHTML(title)
        let bodyHTML = markdownToHTMLBody(markdown)
        let bg = dark ? "#191918" : "#FCFBF9"
        let fg = dark ? "#E6E5E0" : "#1E1E1D"
        let muted = dark ? "#9A9890" : "#6F6D66"
        let border = dark ? "#2E2E2B" : "#E6E4DD"
        let codeBg = dark ? "#232321" : "#F3F2EC"
        let accent = dark ? "#E0633F" : "#D9532F"

        return """
        <!doctype html>
        <html lang="zh-CN">
        <head>
          <meta charset="utf-8" />
          <meta name="viewport" content="width=device-width, initial-scale=1" />
          <title>\(safeTitle)</title>
          <style>
            body { margin: 0; padding: 36px 22px 72px; background: \(bg); color: \(fg); font-family: -apple-system, "PingFang SC", sans-serif; font-size: 16px; line-height: 1.75; }
            main { max-width: 740px; margin: 0 auto; }
            h1 { font-size: 2em; border-bottom: 1px solid \(border); padding-bottom: 0.3em; }
            h2 { font-size: 1.5em; margin-top: 1.6em; }
            blockquote { margin: 1.2em 0; padding: 0.2em 0 0.2em 1em; border-left: 3px solid \(accent); color: \(muted); }
            code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.88em; background: \(codeBg); padding: 0.16em 0.4em; border-radius: 4px; }
            pre { background: \(codeBg); padding: 14px 16px; border-radius: 8px; overflow-x: auto; border: 1px solid \(border); }
            pre code { background: none; padding: 0; }
            table { width: 100%; border-collapse: collapse; margin: 1.2em 0; }
            th, td { padding: 8px 12px; border: 1px solid \(border); text-align: left; }
            th { background: \(codeBg); }
            hr { border: none; border-top: 1px solid \(border); margin: 1.8em 0; }
            @media print { body { background: #fff; color: #111; padding: 0; } }
          </style>
        </head>
        <body><main>\(bodyHTML)</main></body>
        </html>
        """
    }

    static func writeTempHTML(title: String, markdown: String, dark: Bool) -> URL? {
        let html = standaloneHTML(title: title, markdown: markdown, dark: dark)
        let stem = (title as NSString).deletingPathExtension
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(stem).html")
        do {
            try Data(html.utf8).write(to: url, options: [.atomic])
            return url
        } catch {
            return nil
        }
    }

    @MainActor
    static func printPDF(title: String, markdown: String) {
        let html = standaloneHTML(title: title, markdown: markdown, dark: false)
        let controller = UIPrintInteractionController.shared
        let info = UIPrintInfo(dictionary: nil)
        info.outputType = .general
        info.jobName = title
        controller.printInfo = info
        controller.printFormatter = UIMarkupTextPrintFormatter(markupText: html)
        controller.present(animated: true, completionHandler: nil)
    }

    private static func escapeHTML(_ raw: String) -> String {
        raw.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
    }

    private static func inlineHTML(_ raw: String) -> String {
        var s = escapeHTML(raw)
        s = s.replacingOccurrences(of: "`([^`]+)`", with: "<code>$1</code>", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\*\\*([^*]+)\\*\\*", with: "<strong>$1</strong>", options: .regularExpression)
        s = s.replacingOccurrences(of: "~~([^~]+)~~", with: "<del>$1</del>", options: .regularExpression)
        s = s.replacingOccurrences(of: "\\*([^*]+)\\*", with: "<em>$1</em>", options: .regularExpression)
        return s
    }

    private static func markdownToHTMLBody(_ md: String) -> String {
        let lines = md.components(separatedBy: .newlines)
        var out: [String] = []
        var i = 0
        while i < lines.count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                i += 1
                var code: [String] = []
                while i < lines.count && !lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                    code.append(escapeHTML(lines[i]))
                    i += 1
                }
                out.append("<pre><code>\(code.joined(separator: "\n"))</code></pre>")
                i += 1
                continue
            }
            if trimmed == "---" || trimmed == "***" {
                out.append("<hr />")
                i += 1
                continue
            }
            if trimmed.hasPrefix("### ") {
                out.append("<h3>\(inlineHTML(String(trimmed.dropFirst(4))))</h3>")
            } else if trimmed.hasPrefix("## ") {
                out.append("<h2>\(inlineHTML(String(trimmed.dropFirst(3))))</h2>")
            } else if trimmed.hasPrefix("# ") {
                out.append("<h1>\(inlineHTML(String(trimmed.dropFirst(2))))</h1>")
            } else if trimmed.hasPrefix("> ") {
                out.append("<blockquote><p>\(inlineHTML(String(trimmed.dropFirst(2))))</p></blockquote>")
            } else if trimmed.hasPrefix("- [x] ") || trimmed.hasPrefix("- [X] ") {
                out.append("<p>☑ \(inlineHTML(String(trimmed.dropFirst(6))))</p>")
            } else if trimmed.hasPrefix("- [ ] ") {
                out.append("<p>☐ \(inlineHTML(String(trimmed.dropFirst(6))))</p>")
            } else if !trimmed.isEmpty {
                out.append("<p>\(inlineHTML(line))</p>")
            }
            i += 1
        }
        return out.joined(separator: "\n")
    }
}
