use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Finds the index of the matching closing `}` for the `{` at `open_idx`, supporting arbitrary nesting.
fn find_matching_brace(s: &str, open_idx: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if *bytes.get(open_idx)? != b'{' {
        return None;
    }
    let mut depth = 0usize;
    for (offset, &b) in bytes[open_idx..].iter().enumerate() {
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(open_idx + offset);
            }
        }
    }
    None
}

/// Replaces a LaTeX command like `\le` only when it is not followed by an ASCII letter
/// (preventing `\le` from corrupting `\leq` or `\left`).
fn replace_latex_cmd(input: &str, cmd: &str, replacement: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find(cmd) {
        out.push_str(&rest[..idx]);
        let after_idx = idx + cmd.len();
        let next_char = rest[after_idx..].chars().next();
        if next_char.is_some_and(|c| c.is_ascii_alphabetic()) {
            out.push_str(cmd);
        } else {
            out.push_str(replacement);
        }
        rest = &rest[after_idx..];
    }
    out.push_str(rest);
    out
}

fn latex_to_typst_math(latex: &str) -> String {
    let mut s = latex.trim().to_string();

    // Symbol commands with ASCII letter names use boundary-aware replacement
    let cmd_replacements: &[(&str, &str)] = &[
        ("\\infty", "infinity"),
        ("\\int", "integral"),
        ("\\sum", "sum"),
        ("\\prod", "product"),
        ("\\partial", "diff"),
        ("\\nabla", "nabla"),
        ("\\cdot", "dot.op"),
        ("\\times", "times"),
        ("\\pm", "plus.minus"),
        ("\\leq", "<="),
        ("\\le", "<="),
        ("\\geq", ">="),
        ("\\ge", ">="),
        ("\\neq", "!="),
        ("\\ne", "!="),
        ("\\approx", "approx"),
        ("\\equiv", "equiv"),
        ("\\rightarrow", "->"),
        ("\\Rightarrow", "=>"),
        ("\\to", "->"),
        ("\\alpha", "alpha"),
        ("\\beta", "beta"),
        ("\\gamma", "gamma"),
        ("\\delta", "delta"),
        ("\\epsilon", "epsilon"),
        ("\\theta", "theta"),
        ("\\lambda", "lambda"),
        ("\\mu", "mu"),
        ("\\pi", "pi"),
        ("\\sigma", "sigma"),
        ("\\omega", "omega"),
        ("\\quad", " quad "),
        ("\\left", ""),
        ("\\right", ""),
    ];
    for (from, to) in cmd_replacements {
        s = replace_latex_cmd(&s, from, to);
    }

    // Punctuation spacing commands
    s = s.replace("\\,", " thin ").replace("\\;", " med ");

    // Recursively transform \frac{num}{den}, \sqrt{inner}, _{sub}, ^{sup} with nested brace support
    let mut changed = true;
    let mut guard = 0;
    while changed && guard < 32 {
        changed = false;
        guard += 1;

        if let Some(idx) = s.find("\\frac{")
            && let Some(c1) = find_matching_brace(&s, idx + 5)
            && s.as_bytes().get(c1 + 1) == Some(&b'{')
            && let Some(c2) = find_matching_brace(&s, c1 + 1)
        {
            let num = latex_to_typst_math(&s[idx + 6..c1]);
            let den = latex_to_typst_math(&s[c1 + 2..c2]);
            s.replace_range(idx..=c2, &format!("({num})/({den})"));
            changed = true;
            continue;
        }

        if let Some(idx) = s.find("\\sqrt{")
            && let Some(close) = find_matching_brace(&s, idx + 5)
        {
            let inner = latex_to_typst_math(&s[idx + 6..close]);
            s.replace_range(idx..=close, &format!("sqrt({inner})"));
            changed = true;
            continue;
        }

        for prefix in ["_{", "^{"] {
            let op = &prefix[..1];
            if let Some(idx) = s.find(prefix)
                && let Some(close) = find_matching_brace(&s, idx + 1)
            {
                let inner = latex_to_typst_math(&s[idx + 2..close]);
                s.replace_range(idx..=close, &format!("{op}({inner})"));
                changed = true;
                break;
            }
        }
    }

    s.trim().to_string()
}

fn escape_typst_with_math(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$'
            && (i + 1 >= chars.len() || chars[i + 1] != '$')
            && let Some(end_rel) = chars[i + 1..].iter().position(|&c| c == '$')
        {
            let inner: String = chars[i + 1..i + 1 + end_rel].iter().collect();
            if !inner.trim().is_empty() && !inner.contains('\n') {
                out.push('$');
                out.push_str(&latex_to_typst_math(&inner));
                out.push('$');
                i = i + 1 + end_rel + 1;
                continue;
            }
        }
        match chars[i] {
            '#' | '$' | '*' | '_' | '<' | '>' | '@' | '\\' => {
                out.push('\\');
                out.push(chars[i]);
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn extract_display_math(content: &str) -> (String, Vec<String>) {
    let mut blocks = Vec::new();
    let mut out = String::with_capacity(content.len());
    let mut lines = content.lines().peekable();
    let mut in_fence = false;

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if !in_fence && trimmed == "$$" {
            let mut math_lines = Vec::new();
            for next_line in lines.by_ref() {
                if next_line.trim() == "$$" {
                    break;
                }
                math_lines.push(next_line);
            }
            let idx = blocks.len();
            blocks.push(latex_to_typst_math(&math_lines.join("\n")));
            out.push_str(&format!("\nKERNOMATHBLOCK{idx}END\n\n"));
        } else if !in_fence
            && trimmed.starts_with("$$")
            && trimmed.ends_with("$$")
            && trimmed.len() > 4
        {
            let inner = &trimmed[2..trimmed.len() - 2];
            let idx = blocks.len();
            blocks.push(latex_to_typst_math(inner));
            out.push_str(&format!("\nKERNOMATHBLOCK{idx}END\n\n"));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }

    (out, blocks)
}

/// Transpiles Markdown into clean, publication-grade Typst source with CJK & math support.
pub fn markdown_to_typst(title: &str, content: &str) -> String {
    let (preprocessed, math_blocks) = extract_display_math(content);
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(&preprocessed, opts);
    let safe_title = title.replace('"', "\\\"");

    let mut out = format!(
        r##"// Generated by Kerno (Rust Markdown Editor)
#set document(title: "{safe_title}")
#set page(paper: "a4", margin: (x: 2.2cm, y: 2.4cm), numbering: "1")
#set text(
  font: ("PingFang SC", "Microsoft YaHei", "Noto Sans CJK SC", "Segoe UI", "Inter"),
  size: 10.5pt,
  fill: rgb("#1e1e1d"),
)
#set par(leading: 0.78em, justify: false)
#show heading.where(level: 1): it => block(below: 0.9em, above: 1.4em)[#text(size: 1.75em, weight: "bold", it)]
#show heading.where(level: 2): it => block(below: 0.7em, above: 1.2em)[#text(size: 1.35em, weight: "semibold", it)]
#show heading.where(level: 3): it => block(below: 0.5em, above: 1.0em)[#text(size: 1.12em, weight: "semibold", it)]
#show raw.where(block: true): it => block(
  width: 100%,
  fill: rgb("#f4f3ee"),
  inset: 10pt,
  radius: 5pt,
  stroke: 0.5pt + rgb("#e4e2da"),
  it
)

"##
    );

    let mut in_code_block = false;
    let mut in_blockquote = false;
    let mut list_stack: Vec<bool> = Vec::new(); // true = ordered, false = unordered
    let mut in_table = false;
    let mut table_cols = 0usize;
    let mut table_cells: Vec<String> = Vec::new();
    let mut current_cell = String::new();
    let mut in_cell = false;

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let hashes = match level {
                    HeadingLevel::H1 => "=",
                    HeadingLevel::H2 => "==",
                    HeadingLevel::H3 => "===",
                    HeadingLevel::H4 => "====",
                    HeadingLevel::H5 => "=====",
                    HeadingLevel::H6 => "======",
                };
                out.push_str(&format!("\n{hashes} "));
            }
            Event::End(TagEnd::Heading(_)) => out.push_str("\n\n"),

            Event::Start(Tag::Paragraph) => {
                if in_blockquote {
                    out.push_str(
                        "#block(inset: (left: 10pt), stroke: (left: 2.5pt + rgb(\"#d9532f\")))[",
                    );
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if in_blockquote {
                    out.push_str("]\n\n");
                } else if list_stack.is_empty() {
                    out.push_str("\n\n");
                } else {
                    out.push('\n');
                }
            }

            Event::Start(Tag::BlockQuote(_)) => in_blockquote = true,
            Event::End(TagEnd::BlockQuote(_)) => in_blockquote = false,

            Event::Start(Tag::Strong) => {
                if in_cell {
                    current_cell.push('*');
                } else {
                    out.push('*');
                }
            }
            Event::End(TagEnd::Strong) => {
                if in_cell {
                    current_cell.push('*');
                } else {
                    out.push('*');
                }
            }

            Event::Start(Tag::Emphasis) => {
                if in_cell {
                    current_cell.push('_');
                } else {
                    out.push('_');
                }
            }
            Event::End(TagEnd::Emphasis) => {
                if in_cell {
                    current_cell.push('_');
                } else {
                    out.push('_');
                }
            }

            Event::Start(Tag::Strikethrough) => {
                if in_cell {
                    current_cell.push_str("#strike[");
                } else {
                    out.push_str("#strike[");
                }
            }
            Event::End(TagEnd::Strikethrough) => {
                if in_cell {
                    current_cell.push(']');
                } else {
                    out.push(']');
                }
            }

            Event::Start(Tag::CodeBlock(kind)) => {
                in_code_block = true;
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => {
                        l.split_whitespace().next().unwrap_or("").to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                out.push_str(&format!("\n```{lang}\n"));
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
                out.push_str("```\n\n");
            }

            Event::Start(Tag::List(first)) => {
                list_stack.push(first.is_some());
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
                if list_stack.is_empty() {
                    out.push('\n');
                }
            }
            Event::Start(Tag::Item) => {
                let indent = "  ".repeat(list_stack.len().saturating_sub(1));
                let marker = if *list_stack.last().unwrap_or(&false) {
                    "+"
                } else {
                    "-"
                };
                out.push_str(&format!("{indent}{marker} "));
            }
            Event::End(TagEnd::Item) => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }

            Event::TaskListMarker(checked) => {
                out.push_str(if checked { "[x] " } else { "[ ] " });
            }

            Event::Start(Tag::Image { dest_url, .. }) => {
                let safe_url = dest_url.replace('"', "\\\"");
                let snippet = format!("\n#figure(image(\"{safe_url}\", width: 88%))\n");
                if in_cell {
                    current_cell.push_str(&snippet);
                } else {
                    out.push_str(&snippet);
                }
            }
            Event::End(TagEnd::Image) => {}

            Event::Start(Tag::Link { dest_url, .. }) => {
                let prefix = format!("#link(\"{}\")[", dest_url.replace('"', "\\\""));
                if in_cell {
                    current_cell.push_str(&prefix);
                } else {
                    out.push_str(&prefix);
                }
            }
            Event::End(TagEnd::Link) => {
                if in_cell {
                    current_cell.push(']');
                } else {
                    out.push(']');
                }
            }

            Event::Start(Tag::Table(aligns)) => {
                in_table = true;
                table_cols = aligns.len().max(1);
                table_cells.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                out.push_str(&format!(
                    "\n#table(columns: {table_cols}, stroke: 0.5pt + rgb(\"#dcdad2\"), inset: 6pt,\n"
                ));
                for cell in &table_cells {
                    out.push_str(&format!("  [{cell}],\n"));
                }
                out.push_str(")\n\n");
                table_cells.clear();
            }
            Event::Start(Tag::TableCell) => {
                in_cell = true;
                current_cell.clear();
            }
            Event::End(TagEnd::TableCell) => {
                in_cell = false;
                table_cells.push(current_cell.trim().to_string());
                current_cell.clear();
            }

            Event::Code(code) => {
                let snippet = format!("`{code}`");
                if in_cell {
                    current_cell.push_str(&snippet);
                } else {
                    out.push_str(&snippet);
                }
            }
            Event::Text(text) => {
                if in_code_block {
                    out.push_str(&text);
                } else if in_cell {
                    current_cell.push_str(&escape_typst_with_math(&text));
                } else if !in_table {
                    out.push_str(&escape_typst_with_math(&text));
                }
            }
            Event::SoftBreak => {
                if !in_cell {
                    out.push('\n');
                }
            }
            Event::HardBreak => {
                if !in_cell {
                    out.push_str(" \\\n");
                }
            }
            Event::Rule => {
                out.push_str("\n#line(length: 100%, stroke: 0.6pt + rgb(\"#e0ded6\"))\n\n");
            }
            _ => {}
        }
    }

    for (idx, typst_math) in math_blocks.iter().enumerate() {
        let placeholder = format!("KERNOMATHBLOCK{idx}END");
        let rendered = format!("$ {typst_math} $");
        out = out.replace(&placeholder, &rendered);
    }

    out
}

pub fn export_typst_or_pdf(
    out_path: &str,
    title: &str,
    content: &str,
    doc_path: Option<&str>,
) -> Result<String, String> {
    let typst_src = markdown_to_typst(title, content);
    let target = Path::new(out_path);
    let is_pdf = target
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);

    if !is_pdf {
        crate::workspace::write_text_file(out_path, &typst_src)
            .map_err(|e| format!("写入 .typ 文件失败: {e}"))?;
        return Ok("已导出 Typst 源码 (.typ)".into());
    }

    // Place temp .typ next to the source document when available so relative image paths resolve.
    let base_dir = doc_path
        .and_then(|p| Path::new(p).parent())
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);

    let tmp_typ = base_dir.join(format!(
        ".kerno-export-{}-{}.typ",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::write(&tmp_typ, &typst_src).map_err(|e| format!("写入临时 Typst 文件失败: {e}"))?;

    let mut cmd = Command::new("typst");
    cmd.arg("compile")
        .arg("--root")
        .arg(&base_dir)
        .arg(&tmp_typ)
        .arg(target);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let res = cmd.output();
    let _ = fs::remove_file(&tmp_typ);

    match res {
        Ok(output) if output.status.success() => Ok("已通过 Typst 编译导出 PDF".into()),
        Ok(output) => Err(format!(
            "Typst 编译失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Err(_) => Err(
            "未检测到系统安装的 typst CLI；可先导出 .typ 文件或使用内置「打印 / PDF」功能".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transpiles_headings_tables_and_keeps_codeblocks_raw() {
        let md = "# 标题\n\n正文包含 #tag 与 **粗体**\n\n```rust\nlet x = \"#not_escaped\";\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let typ = markdown_to_typst("测试", md);
        assert!(typ.contains("= 标题"));
        assert!(typ.contains("\\#tag"));
        assert!(typ.contains("*粗体*"));
        // Code block content must NOT be escaped
        assert!(typ.contains("let x = \"#not_escaped\";"));
        assert!(typ.contains("#table(columns: 2"));
    }

    #[test]
    fn transpiles_inline_and_display_latex_math_to_typst() {
        let md = "行内 $E = mc^2$ 公式。\n\n$$\n\\int_{-\\infty}^{\\infty} e^{-x^2} \\, dx = \\sqrt{\\pi}\n$$\n";
        let typ = markdown_to_typst("公式", md);
        assert!(typ.contains("$E = mc^2$"));
        assert!(typ.contains("integral_(-infinity)^(infinity)"));
        assert!(typ.contains("sqrt(pi)"));
    }

    #[test]
    fn transpiles_nested_latex_braces_and_images_to_typst() {
        let md = "嵌套公式 $\\frac{\\sqrt{a + b}}{c^{2}}$\n\n![示意图](assets/demo.png)\n";
        let typ = markdown_to_typst("图与公式", md);
        assert!(typ.contains("$(sqrt(a + b))/(c^(2))$"));
        assert!(typ.contains("#figure(image(\"assets/demo.png\", width: 88%))"));
    }

    #[test]
    fn preserves_latex_command_boundaries_and_single_line_display_math() {
        let md = "边界测试 $\\left( x \\leq y \\geq z \\neq 0 \\right)$\n\n$$ a + b = c $$\n";
        let typ = markdown_to_typst("边界", md);
        assert!(!typ.contains("<=q"));
        assert!(!typ.contains("<=ft"));
        assert!(!typ.contains(">=q"));
        assert!(!typ.contains("!=q"));
        assert!(typ.contains("$( x <= y >= z != 0 )$"));
        assert!(typ.contains("$ a + b = c $"));
    }
}
