use ammonia::{Builder, UrlRelative};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct HeadingItem {
    pub level: u8,
    pub text: String,
    pub line: usize,
    pub id: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocStats {
    pub words: usize,
    pub chars: usize,
    pub chars_no_space: usize,
    pub lines: usize,
    pub reading_minutes: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct AnalysisResult {
    pub outline: Vec<HeadingItem>,
    pub stats: DocStats,
}

fn cmark_options() -> Options {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_SMART_PUNCTUATION);
    opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    opts
}

fn level_to_u8(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

fn slugify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_dash = false;
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Computes heading outline with exact 1-based line numbers using byte offsets.
pub fn parse_outline(content: &str) -> Vec<HeadingItem> {
    let mut headings = Vec::new();
    let parser = Parser::new_ext(content, cmark_options()).into_offset_iter();

    let mut current_level: Option<u8> = None;
    let mut current_text = String::new();
    let mut current_offset: usize = 0;

    for (event, range) in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current_level = Some(level_to_u8(level));
                current_text.clear();
                current_offset = range.start;
            }
            Event::Text(t) | Event::Code(t) => {
                if current_level.is_some() {
                    current_text.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if current_level.is_some() {
                    current_text.push(' ');
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(level) = current_level.take() {
                    let text = current_text.trim().to_string();
                    if !text.is_empty() {
                        let line = content[..current_offset.min(content.len())]
                            .bytes()
                            .filter(|&b| b == b'\n')
                            .count()
                            + 1;
                        let id = slugify(&text);
                        headings.push(HeadingItem {
                            level,
                            text,
                            line,
                            id,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    headings
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0xF900..=0xFAFF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// Counts CJK characters individually + Latin/numeric words, matching Typora's word counting.
pub fn compute_stats(content: &str) -> DocStats {
    let mut words = 0usize;
    let mut in_latin_word = false;
    let mut chars = 0usize;
    let mut chars_no_space = 0usize;

    for ch in content.chars() {
        chars += 1;
        if !ch.is_whitespace() {
            chars_no_space += 1;
        }
        if is_cjk(ch) {
            words += 1;
            in_latin_word = false;
        } else if ch.is_alphanumeric() || ch == '\'' || ch == '-' {
            if !in_latin_word {
                words += 1;
                in_latin_word = true;
            }
        } else {
            in_latin_word = false;
        }
    }

    let lines = if content.is_empty() {
        1
    } else {
        content.bytes().filter(|&b| b == b'\n').count() + 1
    };

    let reading_minutes = if words == 0 {
        0
    } else {
        (words as f64 / 260.0).ceil() as usize
    };

    DocStats {
        words,
        chars,
        chars_no_space,
        lines,
        reading_minutes,
    }
}

pub fn analyze_document(content: &str) -> AnalysisResult {
    AnalysisResult {
        outline: parse_outline(content),
        stats: compute_stats(content),
    }
}

pub fn sanitize_markdown_html(raw_html: &str) -> String {
    let mut tags: HashSet<&str> = [
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "p",
        "br",
        "hr",
        "strong",
        "b",
        "em",
        "i",
        "del",
        "s",
        "code",
        "pre",
        "blockquote",
        "ul",
        "ol",
        "li",
        "table",
        "thead",
        "tbody",
        "tfoot",
        "tr",
        "th",
        "td",
        "a",
        "img",
        "input",
        "span",
        "div",
        "sup",
        "sub",
        "dl",
        "dt",
        "dd",
        "details",
        "summary",
        "kbd",
        "mark",
    ]
    .into_iter()
    .collect();

    let mut tag_attrs: HashMap<&str, HashSet<&str>> = HashMap::new();
    tag_attrs.insert("a", ["href", "title"].into_iter().collect());
    tag_attrs.insert(
        "img",
        ["src", "alt", "title", "width", "height"]
            .into_iter()
            .collect(),
    );
    tag_attrs.insert(
        "input",
        ["type", "checked", "disabled"].into_iter().collect(),
    );
    tag_attrs.insert("th", ["align"].into_iter().collect());
    tag_attrs.insert("td", ["align"].into_iter().collect());
    tag_attrs.insert("ol", ["start"].into_iter().collect());

    let schemes: HashSet<&str> = ["http", "https", "mailto"].into_iter().collect();

    let mut builder = Builder::empty();
    builder
        .tags(std::mem::take(&mut tags))
        .tag_attributes(tag_attrs)
        .generic_attributes(["class", "id"].into_iter().collect())
        .url_schemes(schemes)
        .url_relative(UrlRelative::PassThrough)
        .link_rel(Some("noopener noreferrer"));

    builder.clean(raw_html).to_string()
}

pub fn render_html_fragment(content: &str) -> String {
    let parser = Parser::new_ext(content, cmark_options());
    let mut html_output = String::with_capacity(content.len() * 2);
    html::push_html(&mut html_output, parser);
    sanitize_markdown_html(&html_output)
}

pub fn export_standalone_html(title: &str, content: &str, dark: bool) -> String {
    let body = render_html_fragment(content);
    let safe_title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");

    let (bg, fg, muted, border, code_bg, accent) = if dark {
        (
            "#191918", "#E6E5E0", "#9A9890", "#2E2E2B", "#232321", "#E0633F",
        )
    } else {
        (
            "#FCFBF9", "#1E1E1D", "#6F6D66", "#E6E4DD", "#F3F2EC", "#D9532F",
        )
    };

    format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{safe_title}</title>
  <style>
    :root {{
      --bg: {bg};
      --fg: {fg};
      --muted: {muted};
      --border: {border};
      --code-bg: {code_bg};
      --accent: {accent};
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      padding: 48px 24px 88px;
      background: var(--bg);
      color: var(--fg);
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", sans-serif;
      font-size: 16px;
      line-height: 1.78;
      -webkit-font-smoothing: antialiased;
    }}
    main {{
      max-width: 780px;
      margin: 0 auto;
    }}
    h1, h2, h3, h4, h5, h6 {{
      margin-top: 1.8em;
      margin-bottom: 0.65em;
      font-weight: 650;
      line-height: 1.3;
      letter-spacing: -0.015em;
    }}
    h1 {{ font-size: 2.1em; padding-bottom: 0.3em; border-bottom: 1px solid var(--border); }}
    h2 {{ font-size: 1.55em; }}
    h3 {{ font-size: 1.25em; }}
    a {{ color: var(--accent); text-decoration: none; }}
    a:hover {{ text-decoration: underline; }}
    blockquote {{
      margin: 1.2em 0;
      padding: 0.2em 0 0.2em 1.1em;
      border-left: 3px solid var(--accent);
      color: var(--muted);
    }}
    code {{
      font-family: ui-monospace, SFMono-Regular, "JetBrains Mono", Menlo, Consolas, monospace;
      font-size: 0.88em;
      background: var(--code-bg);
      padding: 0.16em 0.42em;
      border-radius: 5px;
    }}
    pre {{
      background: var(--code-bg);
      padding: 16px 18px;
      border-radius: 8px;
      overflow-x: auto;
      border: 1px solid var(--border);
    }}
    pre code {{ background: none; padding: 0; font-size: 0.88em; }}
    table {{
      width: 100%;
      border-collapse: collapse;
      margin: 1.4em 0;
    }}
    th, td {{
      padding: 9px 13px;
      border: 1px solid var(--border);
      text-align: left;
    }}
    th {{ background: var(--code-bg); font-weight: 600; }}
    hr {{ border: none; border-top: 1px solid var(--border); margin: 2em 0; }}
    img {{ max-width: 100%; border-radius: 6px; }}
    @media print {{
      body {{ background: #fff; color: #111; padding: 0; }}
      main {{ max-width: 100%; }}
    }}
  </style>
</head>
<body>
  <main>{body}</main>
</body>
</html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_tracks_exact_lines_for_lf_and_crlf() {
        let doc = "# 标题一\r\n正文\r\n\r\n## Using `Vec<T>`\r\n### 子节\r\n";
        let outline = parse_outline(doc);
        assert_eq!(outline.len(), 3);
        assert_eq!(outline[0].level, 1);
        assert_eq!(outline[0].line, 1);
        assert_eq!(outline[0].text, "标题一");

        assert_eq!(outline[1].level, 2);
        assert_eq!(outline[1].line, 4);
        assert_eq!(outline[1].text, "Using Vec<T>");

        assert_eq!(outline[2].level, 3);
        assert_eq!(outline[2].line, 5);
        assert_eq!(outline[2].text, "子节");
    }

    #[test]
    fn stats_count_cjk_and_latin_accurately() {
        let s = compute_stats("你好世界 hello world 2026");
        // 4 CJK chars + 3 Latin/numeric words = 7
        assert_eq!(s.words, 7);
        assert_eq!(s.lines, 1);
        assert_eq!(s.reading_minutes, 1);

        let empty = compute_stats("");
        assert_eq!(empty.words, 0);
        assert_eq!(empty.reading_minutes, 0);
        assert_eq!(empty.lines, 1);
    }

    #[test]
    fn standalone_html_escapes_title_xss() {
        let html = export_standalone_html("<script>alert(1)</script>", "# Hi", true);
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<title><script>"));
    }

    #[test]
    fn sanitizes_malicious_markdown_html_xss() {
        let malicious = r#"
# Normal Heading

<script>window.__TAURI_INTERNALS__.invoke('delete_document', {path: 'C:/'})</script>
<img src="x" onerror="alert('xss')" />
<a href="javascript:alert(1)">click</a>
<iframe srcdoc="<script>alert(2)</script>"></iframe>
<div onmouseover="evil()">hover</div>
<svg onload="evil()"></svg>

![ok](assets/pic.png)
- [x] task
"#;
        let out = render_html_fragment(malicious);
        assert!(out.contains("<h1>Normal Heading</h1>"));
        assert!(out.contains("assets/pic.png"));
        assert!(out.contains("type=\"checkbox\""));
        assert!(!out.contains("<script"));
        assert!(!out.contains("onerror"));
        assert!(!out.contains("onmouseover"));
        assert!(!out.contains("onload"));
        assert!(!out.contains("javascript:"));
        assert!(!out.contains("<iframe"));
        assert!(!out.contains("<svg"));
    }

    #[test]
    fn sanitizes_advanced_xss_payloads_while_preserving_valid_markdown() {
        let doc = r#"
# Title

| Col A | Col B |
| :--- | ---: |
| `code` | **bold** |

<a href="JaVaScRiPt:alert(1)">mixed-case-js</a>
<a href="data:text/html,<script>alert(1)</script>">data-html</a>
<a href="vbscript:msgbox(1)">vb</a>
<a href="&#106;&#97;&#118;&#97;&#115;&#99;&#114;&#105;&#112;&#116;:alert(1)">entity-js</a>
<object data="evil.swf"></object>
<embed src="evil.swf" />
<form action="https://evil.test"><input type="submit" /></form>
<style>body { display: none; }</style>
<img src="x" srcset="javascript:alert(1)" onclick="evil()" />
<math><mi xlink:href="javascript:alert(1)">x</mi></math>

```html
<script>console.log("safe inside fenced code")</script>
```
"#;
        let out = render_html_fragment(doc);
        assert!(out.contains("<table>"));
        assert!(out.contains("<strong>bold</strong>"));
        assert!(out.contains("&lt;script&gt;console.log"));
        assert!(!out.to_lowercase().contains("javascript:"));
        assert!(!out.to_lowercase().contains("vbscript:"));
        assert!(!out.to_lowercase().contains("data:text/html"));
        assert!(!out.contains("<object"));
        assert!(!out.contains("<embed"));
        assert!(!out.contains("<form"));
        assert!(!out.contains("<style"));
        assert!(!out.contains("onclick"));
        assert!(!out.contains("srcset"));
        assert!(!out.contains("<math"));
    }
}
