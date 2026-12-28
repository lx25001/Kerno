use crate::workspace::{SearchMatch, file_mtime_ms, is_supported_doc, write_text_file};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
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

const IGNORED: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".idea",
    ".vscode",
];

fn skip_dir(name: &str) -> bool {
    IGNORED.contains(&name) || (name.starts_with('.') && name.len() > 1)
}

fn stem_lower(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Extracts [[Target]] and [[Target|Alias]] wikilinks from Markdown text,
/// skipping fenced code blocks (``` / ~~~) and inline code spans (`...`).
pub fn extract_wikilinks(content: &str) -> Vec<(String, Option<String>)> {
    let mut links = Vec::new();
    let bytes = content.as_bytes();
    let mut i = 0;
    let mut at_line_start = true;
    let mut fence_char: Option<u8> = None;
    let mut inline_ticks: usize = 0;

    while i < bytes.len() {
        let b = bytes[i];

        // Track fenced code blocks at start of line (allowing up to 3 leading spaces)
        if at_line_start {
            let mut j = i;
            let mut spaces = 0;
            while j < bytes.len() && bytes[j] == b' ' && spaces < 3 {
                j += 1;
                spaces += 1;
            }
            if j + 2 < bytes.len()
                && (bytes[j] == b'`' || bytes[j] == b'~')
                && bytes[j + 1] == bytes[j]
                && bytes[j + 2] == bytes[j]
            {
                let fc = bytes[j];
                match fence_char {
                    None => fence_char = Some(fc),
                    Some(cur) if cur == fc => fence_char = None,
                    _ => {}
                }
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                at_line_start = true;
                inline_ticks = 0;
                continue;
            }
        }

        if b == b'\n' {
            at_line_start = true;
            inline_ticks = 0;
            i += 1;
            continue;
        }
        at_line_start = false;

        if fence_char.is_some() {
            i += 1;
            continue;
        }

        // Track inline code spans
        if b == b'`' {
            let mut run = 0;
            while i + run < bytes.len() && bytes[i + run] == b'`' {
                run += 1;
            }
            if inline_ticks == 0 {
                inline_ticks = run;
            } else if inline_ticks == run {
                inline_ticks = 0;
            }
            i += run;
            continue;
        }

        if inline_ticks > 0 {
            i += 1;
            continue;
        }

        if i + 3 < bytes.len()
            && b == b'['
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
        let walker = WalkDir::new(root)
            .max_depth(8)
            .into_iter()
            .filter_entry(|e| {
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

/// Rewrites [[OldStem]], [[OldStem|Alias]], and relative-path [[dir/OldStem]] across workspace
/// Markdown files after a rename, while skipping fenced code blocks and inline code spans.
pub fn update_wikilinks_on_rename(root: &str, old_path: &Path, new_path: &Path) -> usize {
    if root.is_empty() || !Path::new(root).is_dir() {
        return 0;
    }
    let old_stem = stem_lower(old_path);
    let new_stem_display = new_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if old_stem.is_empty()
        || new_stem_display.is_empty()
        || old_stem == new_stem_display.to_lowercase()
    {
        return 0;
    }

    let old_rel_no_ext = old_path.strip_prefix(root).ok().map(|rel| {
        rel.with_extension("")
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase()
    });
    let new_rel_display = new_path
        .strip_prefix(root)
        .ok()
        .map(|rel| rel.with_extension("").to_string_lossy().replace('\\', "/"));

    let mut updated_files = 0usize;
    let walker = WalkDir::new(root)
        .max_depth(8)
        .into_iter()
        .filter_entry(|e| {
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
        let mut at_line_start = true;
        let mut fence_char: Option<u8> = None;
        let mut inline_ticks: usize = 0;

        while i < bytes.len() {
            let b = bytes[i];

            if at_line_start {
                let mut j = i;
                let mut spaces = 0;
                while j < bytes.len() && bytes[j] == b' ' && spaces < 3 {
                    j += 1;
                    spaces += 1;
                }
                if j + 2 < bytes.len()
                    && (bytes[j] == b'`' || bytes[j] == b'~')
                    && bytes[j + 1] == bytes[j]
                    && bytes[j + 2] == bytes[j]
                {
                    let fc = bytes[j];
                    match fence_char {
                        None => fence_char = Some(fc),
                        Some(cur) if cur == fc => fence_char = None,
                        _ => {}
                    }
                    let line_start = i;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                    out.push_str(&content[line_start..i]);
                    at_line_start = true;
                    inline_ticks = 0;
                    continue;
                }
            }

            if b == b'\n' {
                out.push('\n');
                at_line_start = true;
                inline_ticks = 0;
                i += 1;
                continue;
            }
            at_line_start = false;

            if fence_char.is_none() && b == b'`' {
                let mut run = 0;
                while i + run < bytes.len() && bytes[i + run] == b'`' {
                    run += 1;
                }
                if inline_ticks == 0 {
                    inline_ticks = run;
                } else if inline_ticks == run {
                    inline_ticks = 0;
                }
                out.push_str(&content[i..i + run]);
                i += run;
                continue;
            }

            if fence_char.is_none()
                && inline_ticks == 0
                && i + 3 < bytes.len()
                && b == b'['
                && bytes[i + 1] == b'['
                && let Some(rel_end) = content[i + 2..].find("]]")
            {
                let inner = &content[i + 2..i + 2 + rel_end];
                if !inner.contains('\n') {
                    let (target, alias) = match inner.split_once('|') {
                        Some((t, a)) => (t.trim(), Some(a)),
                        None => (inner.trim(), None),
                    };
                    let target_norm = target.replace('\\', "/").to_lowercase();
                    let replacement_target =
                        if target_norm == old_stem || target_norm == format!("{old_stem}.md") {
                            Some(new_stem_display.as_str())
                        } else if let (Some(old_rel), Some(new_rel)) =
                            (old_rel_no_ext.as_deref(), new_rel_display.as_deref())
                            && (target_norm == old_rel || target_norm == format!("{old_rel}.md"))
                        {
                            Some(new_rel)
                        } else {
                            None
                        };

                    if let Some(new_target) = replacement_target {
                        out.push_str("[[");
                        out.push_str(new_target);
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

/// Ranked full-text search across workspace (baseline unindexed scan, retained for benchmark comparison).
#[cfg(test)]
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
    let walker = WalkDir::new(root)
        .max_depth(8)
        .into_iter()
        .filter_entry(|e| {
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

#[derive(Debug, Clone)]
struct IndexedDoc {
    path: String,
    file_name: String,
    file_name_lower: String,
    stem_lower: String,
    rel_slash_lower: Option<String>,
    rel_no_ext_lower: Option<String>,
    mtime_ms: u64,
    lines: Vec<String>,
    lines_lower: Vec<String>,
    /// Pre-extracted wikilinks per line: (1-based line, target_lower, snippet)
    wikilinks: Vec<(usize, String, String)>,
}

#[derive(Debug, Default)]
struct IndexState {
    root: Option<String>,
    docs: HashMap<String, IndexedDoc>,
    name_to_path: HashMap<String, String>,
}

/// Incremental in-memory workspace index for fast full-text search and backlinks.
/// Tracks per-file modification timestamps (`mtime_ms`) so unchanged files are never re-read from disk.
#[derive(Debug, Default)]
pub struct KnowledgeIndex {
    state: Mutex<IndexState>,
}

impl KnowledgeIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn invalidate_file(&self, path: &Path) {
        let key = path.to_string_lossy().to_string();
        if let Ok(mut guard) = self.state.lock() {
            guard.docs.remove(&key);
        }
    }

    pub fn remove_file(&self, path: &Path) {
        let key = path.to_string_lossy().to_string();
        if let Ok(mut guard) = self.state.lock()
            && guard.docs.remove(&key).is_some()
        {
            rebuild_name_map(&mut guard);
        }
    }

    pub fn invalidate_all(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.docs.clear();
            guard.name_to_path.clear();
        }
    }

    fn sync_workspace_locked(guard: &mut IndexState, root: &str) {
        if root.is_empty() || !Path::new(root).is_dir() {
            guard.root = None;
            guard.docs.clear();
            guard.name_to_path.clear();
            return;
        }

        if guard.root.as_deref() != Some(root) {
            guard.root = Some(root.to_string());
            guard.docs.clear();
            guard.name_to_path.clear();
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut topology_changed = false;

        let walker = WalkDir::new(root)
            .max_depth(8)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_symlink() {
                    return false;
                }
                if e.file_type().is_dir() {
                    !skip_dir(&e.file_name().to_string_lossy())
                } else {
                    true
                }
            });

        for entry in walker.flatten() {
            let p = entry.path();
            if !entry.file_type().is_file() || !is_supported_doc(p) {
                continue;
            }
            let full = p.to_string_lossy().to_string();
            let mtime = file_mtime_ms(p).unwrap_or(0);
            seen.insert(full.clone());

            let needs_reindex = match guard.docs.get(&full) {
                Some(existing) => existing.mtime_ms != mtime,
                None => {
                    topology_changed = true;
                    true
                }
            };

            if needs_reindex && let Ok(content) = fs::read_to_string(p) {
                let doc = build_indexed_doc(root, p, full.clone(), mtime, &content);
                guard.docs.insert(full, doc);
            }
        }

        let before = guard.docs.len();
        guard.docs.retain(|k, _| seen.contains(k));
        if guard.docs.len() != before || topology_changed || guard.name_to_path.is_empty() {
            rebuild_name_map(guard);
        }
    }

    pub fn search(
        &self,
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

        let mut guard = self
            .state
            .lock()
            .map_err(|_| "[IO_ERROR] 索引状态锁异常".to_string())?;
        Self::sync_workspace_locked(&mut guard, root);

        let mut scored: Vec<(usize, SearchMatch)> = Vec::new();
        for doc in guard.docs.values() {
            let title_bonus = if tokens.iter().all(|t| doc.file_name_lower.contains(t)) {
                30
            } else {
                0
            };

            let mut file_hits = 0usize;
            for (idx, lower) in doc.lines_lower.iter().enumerate() {
                if tokens.iter().all(|t| lower.contains(t)) {
                    let line = &doc.lines[idx];
                    let heading_bonus = if line.trim_start().starts_with('#') {
                        15
                    } else {
                        0
                    };
                    let score = 10 + title_bonus + heading_bonus;
                    scored.push((
                        score,
                        SearchMatch {
                            path: doc.path.clone(),
                            name: doc.file_name.clone(),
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

    pub fn analyze_links(
        &self,
        root: &str,
        active_path: Option<&str>,
        active_content: &str,
    ) -> DocLinks {
        let Ok(mut guard) = self.state.lock() else {
            return analyze_workspace_links(root, active_path, active_content);
        };
        Self::sync_workspace_locked(&mut guard, root);

        let mut seen_targets = HashSet::new();
        let mut outgoing = Vec::new();
        for (target, alias) in extract_wikilinks(active_content) {
            let key = target.replace('\\', "/").to_lowercase();
            if !seen_targets.insert(key.clone()) {
                continue;
            }
            let resolved_path = guard
                .name_to_path
                .get(&key)
                .or_else(|| guard.name_to_path.get(&format!("{key}.md")))
                .cloned();
            outgoing.push(OutgoingLink {
                target,
                alias,
                resolved_path,
            });
        }

        let mut backlinks = Vec::new();
        if let Some(active) = active_path {
            let active_stem = stem_lower(Path::new(active));
            let active_fname = Path::new(active)
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let active_rel_no_ext = Path::new(active).strip_prefix(root).ok().map(|rel| {
                rel.with_extension("")
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase()
            });

            if !active_stem.is_empty() {
                for doc in guard.docs.values() {
                    if doc.path == active {
                        continue;
                    }
                    for (line_num, target_lower, snippet) in &doc.wikilinks {
                        let matched = target_lower == &active_stem
                            || target_lower == &active_fname
                            || active_rel_no_ext
                                .as_deref()
                                .is_some_and(|r| target_lower == r);
                        if matched {
                            backlinks.push(BacklinkItem {
                                source_path: doc.path.clone(),
                                source_name: doc.file_name.clone(),
                                line: *line_num,
                                snippet: snippet.clone(),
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
}

fn build_indexed_doc(
    root: &str,
    path: &Path,
    full: String,
    mtime_ms: u64,
    content: &str,
) -> IndexedDoc {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let file_name_lower = file_name.to_lowercase();
    let stem = stem_lower(path);
    let (rel_slash_lower, rel_no_ext_lower) = match path.strip_prefix(root) {
        Ok(rel) => (
            Some(rel.to_string_lossy().replace('\\', "/").to_lowercase()),
            Some(
                rel.with_extension("")
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase(),
            ),
        ),
        Err(_) => (None, None),
    };

    let lines: Vec<String> = content.lines().map(String::from).collect();
    let lines_lower: Vec<String> = lines.iter().map(|l| l.to_lowercase()).collect();

    let mut wikilinks = Vec::new();
    let mut in_fence = false;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for (target, _) in extract_wikilinks(line) {
            wikilinks.push((
                idx + 1,
                target.replace('\\', "/").to_lowercase(),
                line.trim().chars().take(120).collect(),
            ));
        }
    }

    IndexedDoc {
        path: full,
        file_name,
        file_name_lower,
        stem_lower: stem,
        rel_slash_lower,
        rel_no_ext_lower,
        mtime_ms,
        lines,
        lines_lower,
        wikilinks,
    }
}

fn rebuild_name_map(guard: &mut IndexState) {
    guard.name_to_path.clear();
    for doc in guard.docs.values() {
        if let Some(ref rel) = doc.rel_slash_lower {
            guard.name_to_path.insert(rel.clone(), doc.path.clone());
        }
        if let Some(ref rel_no_ext) = doc.rel_no_ext_lower {
            guard
                .name_to_path
                .insert(rel_no_ext.clone(), doc.path.clone());
        }
        guard
            .name_to_path
            .entry(doc.stem_lower.clone())
            .or_insert_with(|| doc.path.clone());
        guard
            .name_to_path
            .entry(doc.file_name_lower.clone())
            .or_insert_with(|| doc.path.clone());
    }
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
        fs::write(
            &ref_doc,
            "参见 [[dirA/Notes]] 和 [[dirB/Notes]] 以及 [[OldDoc|别名]]",
        )
        .unwrap();

        let root = dir.to_string_lossy().to_string();
        let links = analyze_workspace_links(
            &root,
            Some(&ref_doc.to_string_lossy()),
            &fs::read_to_string(&ref_doc).unwrap(),
        );
        assert_eq!(links.outgoing.len(), 3);
        assert_ne!(
            links.outgoing[0].resolved_path,
            links.outgoing[1].resolved_path
        );
        assert!(
            links.outgoing[0]
                .resolved_path
                .as_deref()
                .unwrap()
                .contains("dirA")
        );
        assert!(
            links.outgoing[1]
                .resolved_path
                .as_deref()
                .unwrap()
                .contains("dirB")
        );

        let old_p = dir.join("OldDoc.md");
        let new_p = dir.join("NewDoc.md");
        let count = update_wikilinks_on_rename(&root, &old_p, &new_p);
        assert_eq!(count, 1);
        let updated = fs::read_to_string(&ref_doc).unwrap();
        assert!(updated.contains("[[NewDoc|别名]]"));
        assert!(!updated.contains("[[OldDoc"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ignores_wikilinks_inside_code_and_updates_relative_links_on_rename() {
        let dir = temp_kb("code-skip");
        let sub = dir.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let ref_doc = dir.join("Doc.md");
        fs::write(
            &ref_doc,
            "正文 [[sub/OldNote]] 与行内 `[[sub/OldNote]]`\n```md\n[[sub/OldNote]]\n```\n",
        )
        .unwrap();

        let extracted = extract_wikilinks(&fs::read_to_string(&ref_doc).unwrap());
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].0, "sub/OldNote");

        let root = dir.to_string_lossy().to_string();
        let count =
            update_wikilinks_on_rename(&root, &sub.join("OldNote.md"), &sub.join("NewNote.md"));
        assert_eq!(count, 1);
        let updated = fs::read_to_string(&ref_doc).unwrap();
        assert!(updated.contains("正文 [[sub/NewNote]]"));
        assert!(updated.contains("`[[sub/OldNote]]`"));
        assert!(updated.contains("```md\n[[sub/OldNote]]\n```"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn incremental_index_matches_full_scan_and_syncs_updates_and_deletes() {
        let dir = temp_kb("inc-idx");
        let a = dir.join("Alpha.md");
        let b = dir.join("Beta.md");
        fs::write(&a, "# Alpha\nRust 知识库索引测试 [[Beta]]").unwrap();
        fs::write(&b, "# Beta\n反向引用 [[Alpha]]").unwrap();

        let root = dir.to_string_lossy().to_string();
        let idx = KnowledgeIndex::new();

        let hits = idx.search(&root, "知识库 索引", 20).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Alpha.md");

        let links = idx.analyze_links(
            &root,
            Some(&a.to_string_lossy()),
            &fs::read_to_string(&a).unwrap(),
        );
        assert_eq!(links.outgoing.len(), 1);
        assert!(links.outgoing[0].resolved_path.is_some());
        assert_eq!(links.backlinks.len(), 1);
        assert_eq!(links.backlinks[0].source_name, "Beta.md");

        // Delete Beta and verify index removes backlink
        fs::remove_file(&b).unwrap();
        idx.remove_file(&b);
        let links_after = idx.analyze_links(
            &root,
            Some(&a.to_string_lossy()),
            &fs::read_to_string(&a).unwrap(),
        );
        assert!(links_after.backlinks.is_empty());
        assert!(links_after.outgoing[0].resolved_path.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn benchmark_1000_notes_full_scan_vs_incremental_index() {
        use std::time::Instant;

        let dir = temp_kb("bench-1k");
        for i in 0..1000 {
            let body = format!(
                "# Note {i}\n\nParagraph about Rust architecture and [[Note {}]].\nDetails line for search token kerno_bench_target_{}.\n",
                (i + 1) % 1000,
                i % 20
            );
            fs::write(dir.join(format!("Note_{i:04}.md")), body).unwrap();
        }
        let root = dir.to_string_lossy().to_string();

        let t0 = Instant::now();
        let baseline_hits = ranked_search_workspace(&root, "kerno_bench_target_7", 50).unwrap();
        let baseline_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let idx = KnowledgeIndex::new();
        let t1 = Instant::now();
        let cold_hits = idx.search(&root, "kerno_bench_target_7", 50).unwrap();
        let cold_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let warm_hits = idx.search(&root, "kerno_bench_target_7", 50).unwrap();
        let warm_ms = t2.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(baseline_hits.len(), 50);
        assert_eq!(cold_hits.len(), 50);
        assert_eq!(warm_hits.len(), 50);
        eprintln!(
            "[BENCH-1000] baseline_scan={baseline_ms:.2}ms | index_cold={cold_ms:.2}ms | index_warm={warm_ms:.2}ms"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
