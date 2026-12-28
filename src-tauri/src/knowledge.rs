use crate::workspace::{SearchMatch, is_supported_doc, write_text_file};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize)]
pub struct OutgoingLink {
    pub target: String,
    pub alias: Option<String>,
    pub resolved_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BacklinkItem {
    pub source_path: String,
    pub source_name: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocLinks {
    pub outgoing: Vec<OutgoingLink>,
    pub backlinks: Vec<BacklinkItem>,
}

const IGNORED: &[&str] = &[".git", "node_modules", "target", "dist", "build", ".idea", ".vscode"];

fn skip_dir(name: &str) -> bool {
    IGNORED.contains(&name) || (name.starts_with('.') && name.len() > 1)
}

fn stem_lower(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Extracts [[Target]] and [[Target|Alias]] wikilinks from Markdown text.
pub fn extract_wikilinks(content: &str) -> Vec<(String, Option<String>)> {
    let mut links = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == b'['
            && bytes[i + 1] == b'['
            && let Some(rel_end) = content[i + 2..].find("]]")
        {
            let inner = content[i + 2..i + 2 + rel_end].trim();
            if !inner.is_empty() && !inner.contains('\n') {
                if let Some((target, alias)) = inner.split_once('|') {
                    let t = target.trim().to_string();
                    let a = alias.trim().to_string();
                    if !t.is_empty() {
                        links.push((t, if a.is_empty() { None } else { Some(a) }));
                    }
                } else {
                    links.push((inner.to_string(), None));
                }
            }
            i = i + 2 + rel_end + 2;
            continue;
        }
        i += 1;
    }
    links
}

pub fn analyze_workspace_links(
    root: &str,
    active_path: Option<&str>,
    active_content: &str,
) -> DocLinks {
    let mut name_to_path: HashMap<String, String> = HashMap::new();
    let mut all_files: Vec<(String, String)> = Vec::new();

    if !root.is_empty() && Path::new(root).is_dir() {
        let walker = WalkDir::new(root).max_depth(8).into_iter().filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().is_dir() {
                !skip_dir(&e.file_name().to_string_lossy())
            } else {
                true
            }
        });

        for entry in walker.flatten() {
            let p = entry.path();
            if p.is_file() && is_supported_doc(p) {
                let full = p.to_string_lossy().to_string();
                let stem = stem_lower(p);
                let fname = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                // Register relative path (without extension & with extension) for same-name disambiguation
                if let Ok(rel) = p.strip_prefix(root) {
                    let rel_slash = rel.to_string_lossy().replace('\\', "/").to_lowercase();
                    name_to_path.insert(rel_slash.clone(), full.clone());
                    let rel_no_ext = rel
                        .with_extension("")
                        .to_string_lossy()
                        .replace('\\', "/")
                        .to_lowercase();
                    name_to_path.insert(rel_no_ext, full.clone());
                }
                name_to_path.entry(stem).or_insert_with(|| full.clone());
                name_to_path
                    .entry(fname.to_lowercase())
                    .or_insert_with(|| full.clone());
                all_files.push((full, fname));
            }
        }
    }

    // 1. Outgoing links from current document (deduplicated)
    let mut seen_targets = std::collections::HashSet::new();
    let mut outgoing = Vec::new();
    for (target, alias) in extract_wikilinks(active_content) {
        let key = target.to_lowercase();
        if !seen_targets.insert(key.clone()) {
            continue;
        }
        let resolved_path = name_to_path
            .get(&key)
            .or_else(|| name_to_path.get(&format!("{key}.md")))
            .cloned();
        outgoing.push(OutgoingLink {
            target,
            alias,
            resolved_path,
        });
    }

    // 2. Backlinks pointing to active document
    let mut backlinks = Vec::new();
    if let Some(active) = active_path {
        let active_stem = stem_lower(Path::new(active));
        let active_fname = Path::new(active)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        if !active_stem.is_empty() {
            for (path, fname) in &all_files {
                if path == active {
                    continue;
                }
                let Ok(text) = fs::read_to_string(path) else {
                    continue;
                };
                for (idx, line) in text.lines().enumerate() {
                    let links = extract_wikilinks(line);
                    let matched = links.iter().any(|(t, _)| {
                        let tl = t.to_lowercase();
                        tl == active_stem || tl == active_fname
                    });
                    if matched {
                        backlinks.push(BacklinkItem {
                            source_path: path.clone(),
                            source_name: fname.clone(),
                            line: idx + 1,
                            snippet: line.trim().chars().take(120).collect(),
                        });
                    }
                }
            }
        }
    }

    DocLinks {
        outgoing,
        backlinks,
    }
}

/// Rewrites [[OldStem]] and [[OldStem|Alias]] across workspace Markdown files after a rename.
pub fn update_wikilinks_on_rename(root: &str, old_path: &Path, new_path: &Path) -> usize {
    if root.is_empty() || !Path::new(root).is_dir() {
        return 0;
    }
    let old_stem = stem_lower(old_path);
    let new_stem_display = new_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if old_stem.is_empty() || new_stem_display.is_empty() || old_stem == new_stem_display.to_lowercase() {
        return 0;
    }

    let mut updated_files = 0usize;
    let walker = WalkDir::new(root).max_depth(8).into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        if e.file_type().is_dir() {
            !skip_dir(&e.file_name().to_string_lossy())
        } else {
            true
        }
    });

    for entry in walker.flatten() {
        let p = entry.path();
        if !p.is_file() || !is_supported_doc(p) {
            continue;
        }
        let Ok(content) = fs::read_to_string(p) else {
            continue;
        };
        let mut out = String::with_capacity(content.len());
        let bytes = content.as_bytes();
        let mut i = 0;
        let mut changed = false;

        while i < bytes.len() {
            if i + 3 < bytes.len()
                && bytes[i] == b'['
                && bytes[i + 1] == b'['
                && let Some(rel_end) = content[i + 2..].find("]]")
            {
                let inner = &content[i + 2..i + 2 + rel_end];
                if !inner.contains('\n') {
                    let (target, alias) = match inner.split_once('|') {
                        Some((t, a)) => (t.trim(), Some(a)),
                        None => (inner.trim(), None),
                    };
                    let target_lower = target.to_lowercase();
                    if target_lower == old_stem || target_lower == format!("{old_stem}.md") {
                        out.push_str("[[");
                        out.push_str(&new_stem_display);
                        if let Some(a) = alias {
                            out.push('|');
                            out.push_str(a);
                        }
                        out.push_str("]]");
                        changed = true;
                        i = i + 2 + rel_end + 2;
                        continue;
                    }
                }
            }
            let ch = content[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }

        if changed && write_text_file(&p.to_string_lossy(), &out).is_ok() {
            updated_files += 1;
        }
    }

    updated_files
}

/// Ranked full-text search across workspace: scores file name, heading, and body matches.
pub fn ranked_search_workspace(
    root: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<SearchMatch>, String> {
    let tokens: Vec<String> = query
        .trim()
        .to_lowercase()
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if tokens.is_empty() {
        return Ok(Vec::new());
    }

    let mut scored: Vec<(usize, SearchMatch)> = Vec::new();
    let walker = WalkDir::new(root).max_depth(8).into_iter().filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        if e.file_type().is_dir() {
            !skip_dir(&e.file_name().to_string_lossy())
        } else {
            true
        }
    });

    for entry in walker.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_supported_doc(path) {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let file_name_lower = file_name.to_lowercase();
        let path_str = path.to_string_lossy().to_string();

        let title_bonus = if tokens.iter().all(|t| file_name_lower.contains(t)) {
            30
        } else {
            0
        };

        let mut file_hits = 0usize;
        for (idx, line) in content.lines().enumerate() {
            let lower = line.to_lowercase();
            if tokens.iter().all(|t| lower.contains(t)) {
                let heading_bonus = if line.trim_start().starts_with('#') {
                    15
                } else {
                    0
                };
                let score = 10 + title_bonus + heading_bonus;
                scored.push((
                    score,
                    SearchMatch {
                        path: path_str.clone(),
                        name: file_name.clone(),
                        line: idx + 1,
                        snippet: line.trim().chars().take(120).collect(),
                    },
                ));
                file_hits += 1;
                if file_hits >= 5 {
                    break;
                }
            }
        }
    }

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(scored.into_iter().take(limit).map(|(_, m)| m).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_kb(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kerno-kb-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extracts_wikilinks_and_ignores_malformed() {
        let text = "参考 [[架构设计]] 和 [[Rust 笔记|Rust入门]]，忽略 [[]] 和 [[未闭合";
        let links = extract_wikilinks(text);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0], ("架构设计".to_string(), None));
        assert_eq!(
            links[1],
            ("Rust 笔记".to_string(), Some("Rust入门".to_string()))
        );
    }

    #[test]
    fn resolves_outgoing_and_backlinks_across_workspace() {
        let dir = temp_kb("links");
        let a = dir.join("Alpha.md");
        let b = dir.join("Beta.md");
        fs::write(&a, "# Alpha\n链接到 [[Beta]] 和 [[Missing]]").unwrap();
        fs::write(&b, "# Beta\n反向引用 [[Alpha|主笔记]]").unwrap();

        let root = dir.to_string_lossy().to_string();
        let a_str = a.to_string_lossy().to_string();
        let res = analyze_workspace_links(&root, Some(&a_str), &fs::read_to_string(&a).unwrap());

        assert_eq!(res.outgoing.len(), 2);
        assert!(res.outgoing[0].resolved_path.is_some());
        assert!(res.outgoing[1].resolved_path.is_none());
        assert_eq!(res.backlinks.len(), 1);
        assert_eq!(res.backlinks[0].source_name, "Beta.md");
        assert_eq!(res.backlinks[0].line, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ranked_search_prioritizes_title_and_headings() {
        let dir = temp_kb("search");
        fs::write(dir.join("RustGuide.md"), "# RustGuide\n这是一篇指南").unwrap();
        fs::write(dir.join("Other.md"), "普通正文里提到 rustguide 一次").unwrap();

        let root = dir.to_string_lossy().to_string();
        let hits = ranked_search_workspace(&root, "rustguide", 10).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].name, "RustGuide.md");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn updates_wikilinks_across_workspace_on_rename_and_disambiguates_same_names() {
        let dir = temp_kb("rename-links");
        let sub_a = dir.join("dirA");
        let sub_b = dir.join("dirB");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let target_a = sub_a.join("Notes.md");
        let target_b = sub_b.join("Notes.md");
        let ref_doc = dir.join("Index.md");
        fs::write(&target_a, "# A").unwrap();
        fs::write(&target_b, "# B").unwrap();
        fs::write(&ref_doc, "参见 [[dirA/Notes]] 和 [[dirB/Notes]] 以及 [[OldDoc|别名]]").unwrap();

        let root = dir.to_string_lossy().to_string();
        let links = analyze_workspace_links(&root, Some(&ref_doc.to_string_lossy()), &fs::read_to_string(&ref_doc).unwrap());
        assert_eq!(links.outgoing.len(), 3);
        assert_ne!(links.outgoing[0].resolved_path, links.outgoing[1].resolved_path);
        assert!(links.outgoing[0].resolved_path.as_deref().unwrap().contains("dirA"));
        assert!(links.outgoing[1].resolved_path.as_deref().unwrap().contains("dirB"));

        let old_p = dir.join("OldDoc.md");
        let new_p = dir.join("NewDoc.md");
        let count = update_wikilinks_on_rename(&root, &old_p, &new_p);
        assert_eq!(count, 1);
        let updated = fs::read_to_string(&ref_doc).unwrap();
        assert!(updated.contains("[[NewDoc|别名]]"));
        assert!(!updated.contains("[[OldDoc"));

        let _ = fs::remove_dir_all(&dir);
    }
}
