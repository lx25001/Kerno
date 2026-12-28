use crate::workspace::write_text_file;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftEntry {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub content: String,
    pub updated_at_ms: u64,
}

pub fn default_drafts_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("kerno").join("drafts.json"))
}

pub fn save_drafts_to(file: &Path, drafts: &[DraftEntry]) -> Result<(), String> {
    if drafts.is_empty() {
        return clear_drafts_at(file);
    }
    let json = serde_json::to_string_pretty(drafts)
        .map_err(|e| format!("序列化草稿失败: {e}"))?;
    write_text_file(&file.to_string_lossy(), &json)
}

pub fn load_drafts_from(file: &Path) -> Result<Vec<DraftEntry>, String> {
    if !file.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(file).map_err(|e| format!("读取草稿失败: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("解析草稿数据失败: {e}"))
}

pub fn clear_drafts_at(file: &Path) -> Result<(), String> {
    if file.exists() {
        fs::remove_file(file).map_err(|e| format!("清理草稿文件失败: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_draft_file(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "kerno-draft-{tag}-{}.json",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn saves_recovers_and_clears_unsaved_drafts() {
        let f = temp_draft_file("roundtrip");
        let drafts = vec![
            DraftEntry {
                id: "untitled-1".into(),
                title: "未命名.md".into(),
                path: None,
                content: "# 崩溃前未保存的笔记".into(),
                updated_at_ms: 1700000000000,
            },
            DraftEntry {
                id: "file-2".into(),
                title: "work.md".into(),
                path: Some("C:\\notes\\work.md".into()),
                content: "修改后的正文".into(),
                updated_at_ms: 1700000001000,
            },
        ];

        save_drafts_to(&f, &drafts).unwrap();
        let loaded = load_drafts_from(&f).unwrap();
        assert_eq!(loaded, drafts);

        // Saving empty list clears file cleanly
        save_drafts_to(&f, &[]).unwrap();
        assert!(!f.exists());
        assert!(load_drafts_from(&f).unwrap().is_empty());
    }
}
