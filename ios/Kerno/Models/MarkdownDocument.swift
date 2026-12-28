import Foundation

struct MarkdownHeading: Identifiable, Hashable {
    let id = UUID()
    let level: Int
    let text: String
    let line: Int
}

struct MarkdownStats {
    let words: Int
    let lines: Int
    let readingMinutes: Int
}

struct BacklinkItem: Identifiable, Hashable {
    let id = UUID()
    let sourceDocID: UUID
    let sourceTitle: String
    let line: Int
    let snippet: String
}

struct SearchHit: Identifiable, Hashable {
    let id = UUID()
    let docID: UUID
    let title: String
    let relativePath: String
    let line: Int
    let snippet: String
    let score: Int
}

struct TrashedDocument: Identifiable, Hashable {
    let id = UUID()
    let fileName: String
    let trashURL: URL
    let deletedAt: Date
}

struct MarkdownDocument: Identifiable, Hashable {
    let id: UUID
    var title: String
    var relativePath: String
    var content: String
    var updatedAt: Date

    var folderPath: String {
        let dir = (relativePath as NSString).deletingLastPathComponent
        return dir == "." ? "" : dir
    }

    var stem: String {
        (title as NSString).deletingPathExtension
    }

    var relativeNoExt: String {
        (relativePath as NSString).deletingPathExtension
    }

    var headings: [MarkdownHeading] {
        var result: [MarkdownHeading] = []
        var inFence = false
        for (idx, line) in content.components(separatedBy: .newlines).enumerated() {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                inFence.toggle()
                continue
            }
            if inFence { continue }
            var level = 0
            for ch in trimmed {
                if ch == "#" { level += 1 } else { break }
            }
            if (1...6).contains(level) {
                let rest = trimmed.dropFirst(level)
                if rest.first == " " {
                    let text = rest.trimmingCharacters(in: .whitespaces)
                    if !text.isEmpty {
                        result.append(MarkdownHeading(level: level, text: text, line: idx + 1))
                    }
                }
            }
        }
        return result
    }

    var outgoingWikiLinks: [String] {
        var found: [String] = []
        var seen = Set<String>()
        for (_, target, _) in Self.extractWikiLinksWithLines(from: content) {
            let key = target.lowercased()
            if seen.insert(key).inserted {
                found.append(target)
            }
        }
        return found
    }

    /// Extracts (1-based line, target, snippet) skipping fenced code blocks and inline code spans.
    static func extractWikiLinksWithLines(from text: String) -> [(Int, String, String)] {
        var results: [(Int, String, String)] = []
        var inFence = false
        let pattern = /\[\[([^\]|\n]+)(?:\|[^\]\n]+)?\]\]/

        for (idx, rawLine) in text.components(separatedBy: .newlines).enumerated() {
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                inFence.toggle()
                continue
            }
            if inFence { continue }

            // Strip inline `...` code spans before matching wikilinks
            let stripped = rawLine.replacingOccurrences(of: "`[^`]*`", with: "", options: .regularExpression)
            for match in stripped.matches(of: pattern) {
                let target = String(match.output.1).trimmingCharacters(in: .whitespaces)
                if !target.isEmpty {
                    let snippet = String(trimmed.prefix(100))
                    results.append((idx + 1, target, snippet))
                }
            }
        }
        return results
    }

    var stats: MarkdownStats {
        var words = 0
        var inLatin = false
        for scalar in content.unicodeScalars {
            let v = scalar.value
            let isCJK = (0x4E00...0x9FFF).contains(v)
                || (0x3400...0x4DBF).contains(v)
                || (0x3040...0x30FF).contains(v)
                || (0xAC00...0xD7AF).contains(v)
            if isCJK {
                words += 1
                inLatin = false
            } else if CharacterSet.alphanumerics.contains(scalar) || scalar == "'" || scalar == "-" {
                if !inLatin {
                    words += 1
                    inLatin = true
                }
            } else {
                inLatin = false
            }
        }
        let lines = content.isEmpty ? 1 : content.components(separatedBy: .newlines).count
        let minutes = words == 0 ? 0 : max(1, Int(ceil(Double(words) / 260.0)))
        return MarkdownStats(words: words, lines: lines, readingMinutes: minutes)
    }
}
