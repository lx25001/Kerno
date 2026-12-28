use crate::workspace::{file_mtime_ms, write_text_file};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub const DRAFT_SCHEMA_VERSION: u32 = 2;
pub const MAX_SINGLE_DRAFT_BYTES: usize = 10 * 1024 * 1024; // 10 MiB per draft
pub const MAX_TOTAL_DRAFTS_BYTES: usize = 30 * 1024 * 1024; // 30 MiB total

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DraftEntry {
    pub id: String,
    pub title: String,
    pub path: Option<String>,
    pub content: String,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub file_mtime_ms: Option<u64>,
    #[serde(default)]
    pub disk_newer: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DraftEnvelope {
    version: u32,
    checksum_sha256: String,
    drafts: Vec<DraftEntry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DraftLoadReport {
    pub drafts: Vec<DraftEntry>,
    pub quarantined_corrupt_path: Option<String>,
}

pub fn default_drafts_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("kerno").join("drafts.json"))
}

fn compute_checksum(drafts: &[DraftEntry]) -> Result<String, String> {
    let canonical = serde_json::to_vec(drafts)
        .map_err(|e| format!("[SAVE_FAILED] 序列化草稿校验数据失败: {e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(&canonical);
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn save_drafts_to(file: &Path, drafts: &[DraftEntry]) -> Result<(), String> {
    if drafts.is_empty() {
        return clear_drafts_at(file);
    }

    let mut total_bytes = 0usize;
    let mut enriched = Vec::with_capacity(drafts.len());
    for d in drafts {
        let size = d.content.len();
        if size > MAX_SINGLE_DRAFT_BYTES {
            return Err(format!(
                "[SAVE_FAILED] 草稿「{}」超过单文件上限 (10 MiB)",
                d.title
            ));
        }
        total_bytes += size;
        if total_bytes > MAX_TOTAL_DRAFTS_BYTES {
            return Err("[SAVE_FAILED] 草稿总体积超过上限 (30 MiB)".into());
        }
        let mut entry = d.clone();
        if entry.file_mtime_ms.is_none()
            && let Some(ref p) = entry.path
        {
            entry.file_mtime_ms = file_mtime_ms(Path::new(p));
        }
        entry.disk_newer = false;
        enriched.push(entry);
    }

    let checksum_sha256 = compute_checksum(&enriched)?;
    let envelope = DraftEnvelope {
        version: DRAFT_SCHEMA_VERSION,
        checksum_sha256,
        drafts: enriched,
    };
    let json = serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("[SAVE_FAILED] 序列化草稿失败: {e}"))?;
    write_text_file(&file.to_string_lossy(), &json)
}

fn quarantine_corrupt_file(file: &Path) -> Option<String> {
    let parent = file.parent()?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let quarantine = parent.join(format!("drafts.corrupt.{ts}.json"));
    if fs::rename(file, &quarantine).is_ok() {
        Some(quarantine.to_string_lossy().to_string())
    } else {
        None
    }
}

fn annotate_disk_conflicts(mut drafts: Vec<DraftEntry>) -> Vec<DraftEntry> {
    for d in &mut drafts {
        d.disk_newer = false;
        if let Some(ref p) = d.path
            && let Some(current_mtime) = file_mtime_ms(Path::new(p))
        {
            let baseline = d.file_mtime_ms.unwrap_or(d.updated_at_ms);
            if current_mtime > baseline {
                d.disk_newer = true;
            }
        }
    }
    drafts
}

/// Loads drafts with integrity verification and backward compatibility for v1 JSON arrays.
/// If the draft file is corrupted or fails SHA-256 verification, it is quarantined rather than deleted.
pub fn load_drafts_report_from(file: &Path) -> Result<DraftLoadReport, String> {
    if !file.exists() {
        return Ok(DraftLoadReport {
            drafts: Vec::new(),
            quarantined_corrupt_path: None,
        });
    }
    let raw = fs::read_to_string(file).map_err(|e| format!("[IO_ERROR] 读取草稿失败: {e}"))?;

    // Try v2 envelope first
    if let Ok(env) = serde_json::from_str::<DraftEnvelope>(&raw)
        && env.version == DRAFT_SCHEMA_VERSION
    {
        let expected = compute_checksum(&env.drafts)?;
        if expected == env.checksum_sha256 {
            return Ok(DraftLoadReport {
                drafts: annotate_disk_conflicts(env.drafts),
                quarantined_corrupt_path: None,
            });
        }
        let q = quarantine_corrupt_file(file);
        return Ok(DraftLoadReport {
            drafts: Vec::new(),
            quarantined_corrupt_path: q,
        });
    }

    // Backward-compatible v1 plain array
    if let Ok(legacy) = serde_json::from_str::<Vec<DraftEntry>>(&raw) {
        return Ok(DraftLoadReport {
            drafts: annotate_disk_conflicts(legacy),
            quarantined_corrupt_path: None,
        });
    }

    // Corrupted JSON -> quarantine instead of silently losing evidence
    let q = quarantine_corrupt_file(file);
    Ok(DraftLoadReport {
        drafts: Vec::new(),
        quarantined_corrupt_path: q,
    })
}

pub fn load_drafts_from(file: &Path) -> Result<Vec<DraftEntry>, String> {
    Ok(load_drafts_report_from(file)?.drafts)
}

pub fn clear_drafts_at(file: &Path) -> Result<(), String> {
    if file.exists() {
        fs::remove_file(file).map_err(|e| format!("[IO_ERROR] 清理草稿文件失败: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_draft_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kerno-draft-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir.join("drafts.json")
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
                file_mtime_ms: None,
                disk_newer: false,
            },
            DraftEntry {
                id: "file-2".into(),
                title: "work.md".into(),
                path: Some("C:\\notes\\work.md".into()),
                content: "修改后的正文".into(),
                updated_at_ms: 1700000001000,
                file_mtime_ms: None,
                disk_newer: false,
            },
        ];

        save_drafts_to(&f, &drafts).unwrap();
        let loaded = load_drafts_from(&f).unwrap();
        assert_eq!(loaded, drafts);

        // Saving empty list clears file cleanly
        save_drafts_to(&f, &[]).unwrap();
        assert!(!f.exists());
        assert!(load_drafts_from(&f).unwrap().is_empty());

        let _ = fs::remove_dir_all(f.parent().unwrap());
    }

    #[test]
    fn quarantines_corrupted_or_tampered_draft_file() {
        let f = temp_draft_file("corrupt");
        fs::write(&f, "{ broken json !!!").unwrap();

        let report = load_drafts_report_from(&f).unwrap();
        assert!(report.drafts.is_empty());
        assert!(report.quarantined_corrupt_path.is_some());
        assert!(!f.exists());
        assert!(Path::new(report.quarantined_corrupt_path.as_ref().unwrap()).exists());

        // Checksum mismatch quarantine
        let valid = vec![DraftEntry {
            id: "d1".into(),
            title: "a.md".into(),
            path: None,
            content: "original".into(),
            updated_at_ms: 100,
            file_mtime_ms: None,
            disk_newer: false,
        }];
        save_drafts_to(&f, &valid).unwrap();
        let tampered = fs::read_to_string(&f)
            .unwrap()
            .replace("original", "tampered");
        fs::write(&f, tampered).unwrap();

        let report2 = load_drafts_report_from(&f).unwrap();
        assert!(report2.drafts.is_empty());
        assert!(report2.quarantined_corrupt_path.is_some());

        let _ = fs::remove_dir_all(f.parent().unwrap());
    }

    #[test]
    fn detects_newer_disk_file_conflict_and_supports_legacy_v1_format() {
        let f = temp_draft_file("conflict");
        let doc = f.parent().unwrap().join("note.md");
        fs::write(&doc, "disk newer version").unwrap();

        // Simulate crash draft saved with an older file_mtime_ms
        let draft = vec![DraftEntry {
            id: "c1".into(),
            title: "note.md".into(),
            path: Some(doc.to_string_lossy().to_string()),
            content: "older unsaved draft".into(),
            updated_at_ms: 1000,
            file_mtime_ms: Some(1000),
            disk_newer: false,
        }];
        save_drafts_to(&f, &draft).unwrap();

        let loaded = load_drafts_from(&f).unwrap();
        assert_eq!(loaded.len(), 1);
        assert!(
            loaded[0].disk_newer,
            "must flag disk_newer when disk file is newer than draft"
        );

        // Verify backward compatibility with v1 plain array format
        let legacy_json =
            r#"[{"id":"old","title":"legacy.md","path":null,"content":"v1","updated_at_ms":42}]"#;
        fs::write(&f, legacy_json).unwrap();
        let legacy_loaded = load_drafts_from(&f).unwrap();
        assert_eq!(legacy_loaded.len(), 1);
        assert_eq!(legacy_loaded[0].content, "v1");

        let _ = fs::remove_dir_all(f.parent().unwrap());
    }

    #[test]
    fn enforces_draft_size_limits() {
        let f = temp_draft_file("limit");
        let huge = vec![DraftEntry {
            id: "huge".into(),
            title: "huge.md".into(),
            path: None,
            content: "a".repeat(MAX_SINGLE_DRAFT_BYTES + 1),
            updated_at_ms: 1,
            file_mtime_ms: None,
            disk_newer: false,
        }];
        assert!(save_drafts_to(&f, &huge).is_err());
        let _ = fs::remove_dir_all(f.parent().unwrap());
    }
}
