use crate::workspace::{delete_entry, is_supported_doc, read_text_file, write_text_file};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use walkdir::WalkDir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPublicConfig {
    pub enabled: bool,
    pub server_url: String,
    pub device_id: String,
    pub device_name: String,
    pub has_token: bool,
    pub last_sync_ms: Option<u64>,
    pub last_error: Option<String>,
    pub tracked_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredCredentials {
    enabled: bool,
    server_url: String,
    token: String,
    device_id: String,
    device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncedFileMeta {
    rel_path: String,
    base_sha256: String,
    remote_rev: String,
    last_synced_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SyncStateFile {
    cursor: u64,
    files: HashMap<String, SyncedFileMeta>,
    last_sync_ms: Option<u64>,
    last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReport {
    pub pushed: usize,
    pub pulled: usize,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub conflicts: Vec<String>,
    pub cursor: u64,
    pub synced_at_ms: u64,
}

#[derive(Debug, Deserialize)]
struct ChangeFeedResponse {
    cursor: u64,
    changes: Vec<RemoteChangeEntry>,
}

#[derive(Debug, Deserialize)]
struct RemoteChangeEntry {
    rel_path: String,
    rev: String,
    sha256: String,
    deleted: bool,
}

#[derive(Debug, Deserialize)]
struct DownloadFileResponse {
    rev: String,
    sha256: String,
    content_base64: String,
    deleted: bool,
}

#[derive(Debug, Deserialize)]
struct UploadFileResponse {
    seq: u64,
    rev: String,
    sha256: String,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn default_sync_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("kerno"))
}

fn credentials_path() -> Option<PathBuf> {
    default_sync_dir().map(|d| d.join("sync_credentials.json"))
}

fn state_path_for_workspace(workspace_root: &str) -> Option<PathBuf> {
    let ws_hash = sha256_hex(workspace_root.as_bytes());
    default_sync_dir().map(|d| d.join(format!("sync_state_{}.json", &ws_hash[..12])))
}

fn load_credentials() -> StoredCredentials {
    let Some(path) = credentials_path() else {
        return default_credentials();
    };
    if let Ok(raw) = fs::read_to_string(&path)
        && let Ok(mut creds) = serde_json::from_str::<StoredCredentials>(&raw)
    {
        if creds.device_id.trim().is_empty() {
            creds.device_id = generate_device_id();
        }
        return creds;
    }
    default_credentials()
}

fn default_credentials() -> StoredCredentials {
    StoredCredentials {
        enabled: false,
        server_url: "http://127.0.0.1:8787".into(),
        token: String::new(),
        device_id: generate_device_id(),
        device_name: format!("Kerno-{}", std::env::consts::OS),
    }
}

fn generate_device_id() -> String {
    format!("kerno-{}-{}", std::env::consts::OS, now_ms())
}

pub fn save_sync_config(
    enabled: bool,
    server_url: String,
    token: Option<String>,
    device_name: String,
) -> Result<SyncPublicConfig, String> {
    let clean_url = server_url.trim().trim_end_matches('/').to_string();
    if enabled && !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return Err("[INVALID_INPUT] 同步服务器地址必须以 http:// 或 https:// 开头".into());
    }
    let Some(path) = credentials_path() else {
        return Err("[SAVE_FAILED] 无法定位本地配置目录".into());
    };
    let mut creds = load_credentials();
    creds.enabled = enabled;
    creds.server_url = clean_url;
    if let Some(t) = token
        && !t.trim().is_empty()
    {
        creds.token = t.trim().to_string();
    }
    if !device_name.trim().is_empty() {
        creds.device_name = device_name.trim().to_string();
    }
    let json = serde_json::to_string_pretty(&creds)
        .map_err(|e| format!("[SAVE_FAILED] 序列化同步配置失败: {e}"))?;
    write_text_file(&path.to_string_lossy(), &json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(get_sync_status(None))
}

pub fn get_sync_status(workspace_root: Option<&str>) -> SyncPublicConfig {
    let creds = load_credentials();
    let st = workspace_root
        .and_then(state_path_for_workspace)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|raw| serde_json::from_str::<SyncStateFile>(&raw).ok())
        .unwrap_or_default();

    SyncPublicConfig {
        enabled: creds.enabled,
        server_url: creds.server_url,
        device_id: creds.device_id,
        device_name: creds.device_name,
        has_token: !creds.token.is_empty(),
        last_sync_ms: st.last_sync_ms,
        last_error: st.last_error,
        tracked_files: st.files.len(),
    }
}

fn validate_safe_rel_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\\') || trimmed.starts_with('/') {
        return Err("[UNAUTHORIZED] 非法同步相对路径".into());
    }
    let mut parts = Vec::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(s) => {
                let st = s.to_string_lossy();
                if st == "." || st == ".." || st == ".git" {
                    return Err("[UNAUTHORIZED] 拒绝越权同步路径".into());
                }
                parts.push(st.to_string());
            }
            _ => return Err("[UNAUTHORIZED] 拒绝包含路径穿越的同步路径".into()),
        }
    }
    Ok(parts.join("/"))
}

fn write_conflict_copy(
    workspace_root: &Path,
    rel_path: &str,
    device_name: &str,
    content: &str,
) -> Result<String, String> {
    let orig = Path::new(rel_path);
    let stem = orig
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "note".into());
    let ext = orig
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_else(|| "md".into());
    let safe_dev: String = device_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let conflict_name = format!("{stem}.conflict.{safe_dev}.{}.{ext}", now_ms());
    let conflict_rel = match orig.parent() {
        Some(p) if !p.as_os_str().is_empty() => format!("{}/{conflict_name}", p.to_string_lossy()),
        _ => conflict_name,
    };
    let full = workspace_root.join(&conflict_rel);
    write_text_file(&full.to_string_lossy(), content)?;
    Ok(conflict_rel)
}

pub async fn sync_configured_workspace(workspace_root: &str) -> Result<SyncReport, String> {
    let creds = load_credentials();
    if !creds.enabled {
        return Err("[INVALID_INPUT] Kerno Sync 尚未启用，请先在同步设置中开启".into());
    }
    if creds.token.is_empty() {
        return Err("[UNAUTHORIZED] 缺少同步访问令牌 (Bearer Token)".into());
    }
    let state_file = state_path_for_workspace(workspace_root)
        .ok_or_else(|| "[SAVE_FAILED] 无法定位同步状态文件".to_string())?;
    run_sync_cycle(
        Path::new(workspace_root),
        &state_file,
        &creds.server_url,
        &creds.token,
        &creds.device_id,
        &creds.device_name,
    )
    .await
}

/// Executes a full 3-way bi-directional sync cycle against a Kerno Sync Server.
pub async fn run_sync_cycle(
    workspace_root: &Path,
    state_file: &Path,
    server_url: &str,
    token: &str,
    device_id: &str,
    device_name: &str,
) -> Result<SyncReport, String> {
    let base_url = server_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("[IO_ERROR] 初始化同步 HTTP 客户端失败: {e}"))?;

    let mut state: SyncStateFile = fs::read_to_string(state_file)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();

    // 1. Register / heartbeat device
    let _ = client
        .post(format!("{base_url}/api/v1/devices/register"))
        .bearer_auth(token)
        .json(&serde_json::json!({
            "device_id": device_id,
            "device_name": device_name,
        }))
        .send()
        .await;

    let mut report = SyncReport {
        pushed: 0,
        pulled: 0,
        deleted_local: 0,
        deleted_remote: 0,
        conflicts: Vec::new(),
        cursor: state.cursor,
        synced_at_ms: now_ms(),
    };

    // 2. Pull incremental remote changes since state.cursor
    let feed_resp = client
        .get(format!(
            "{base_url}/api/v1/sync/changes?since={}",
            state.cursor
        ))
        .bearer_auth(token)
        .header("X-Kerno-Device-Id", device_id)
        .send()
        .await
        .map_err(|e| format!("[IO_ERROR] 连接 Kerno Sync 服务器失败: {e}"))?;

    if feed_resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("[UNAUTHORIZED] 同步令牌无效 (401)".into());
    }
    if feed_resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Err("[UNAUTHORIZED] 当前设备已被撤销同步权限 (403)".into());
    }
    if !feed_resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 拉取远端变更失败: HTTP {}",
            feed_resp.status()
        ));
    }

    let feed: ChangeFeedResponse = feed_resp
        .json()
        .await
        .map_err(|e| format!("[CORRUPT_DATA] 解析同步变更列表失败: {e}"))?;

    for ch in feed.changes {
        let Ok(rel) = validate_safe_rel_path(&ch.rel_path) else {
            continue;
        };
        let local_path = workspace_root.join(&rel);
        let prev_meta = state.files.get(&rel).cloned();
        let local_content = if local_path.is_file() {
            read_text_file(&local_path.to_string_lossy()).ok()
        } else {
            None
        };
        let local_sha = local_content.as_ref().map(|c| sha256_hex(c.as_bytes()));
        let local_dirty = match (&local_sha, &prev_meta) {
            (Some(l), Some(m)) => l != &m.base_sha256,
            (Some(_), None) => true,
            (None, _) => false,
        };

        if ch.deleted {
            if local_path.is_file() {
                if !local_dirty {
                    let _ = delete_entry(&local_path.to_string_lossy());
                    report.deleted_local += 1;
                    state.files.remove(&rel);
                } else {
                    // Remote deleted while local modified -> preserve local file & flag conflict
                    report
                        .conflicts
                        .push(format!("{rel} (远端已删，已保留本地修改)"));
                    state.files.remove(&rel);
                }
            } else {
                state.files.remove(&rel);
            }
            continue;
        }

        if local_sha.as_deref() == Some(ch.sha256.as_str()) {
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: ch.sha256,
                    remote_rev: ch.rev,
                    last_synced_ms: now_ms(),
                },
            );
            continue;
        }

        // Download remote file content
        let dl_url = url::Url::parse_with_params(
            &format!("{base_url}/api/v1/sync/files"),
            &[("path", rel.as_str())],
        )
        .map_err(|e| format!("[INVALID_INPUT] 构造下载 URL 失败: {e}"))?;
        let dl_resp = client
            .get(dl_url)
            .bearer_auth(token)
            .header("X-Kerno-Device-Id", device_id)
            .send()
            .await
            .map_err(|e| format!("[IO_ERROR] 下载远端文件失败: {e}"))?;
        if !dl_resp.status().is_success() {
            continue;
        }
        let dl: DownloadFileResponse = dl_resp
            .json()
            .await
            .map_err(|e| format!("[CORRUPT_DATA] 解析远端文件失败: {e}"))?;
        if dl.deleted {
            continue;
        }
        let raw_bytes = base64::engine::general_purpose::STANDARD
            .decode(&dl.content_base64)
            .map_err(|e| format!("[CORRUPT_DATA] 解码远端文件失败: {e}"))?;
        if sha256_hex(&raw_bytes) != dl.sha256 {
            return Err(format!("[CORRUPT_DATA] 文件 {rel} 远端校验和不匹配"));
        }
        let remote_text = String::from_utf8(raw_bytes)
            .map_err(|e| format!("[CORRUPT_DATA] 远端文件不是有效 UTF-8: {e}"))?;

        if local_dirty {
            // 3-way conflict: NEVER overwrite local edits; save remote version as conflict copy
            let conflict_rel =
                write_conflict_copy(workspace_root, &rel, device_name, &remote_text)?;
            report.conflicts.push(conflict_rel);
        } else {
            write_text_file(&local_path.to_string_lossy(), &remote_text)?;
            report.pulled += 1;
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: dl.sha256,
                    remote_rev: dl.rev,
                    last_synced_ms: now_ms(),
                },
            );
        }
    }
    state.cursor = feed.cursor.max(state.cursor);

    // 3. Scan local workspace (no-follow symlinks) and push new/modified docs
    let mut local_seen: HashSet<String> = HashSet::new();
    let walker = WalkDir::new(workspace_root)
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
            let name = e.file_name().to_string_lossy();
            if e.file_type().is_dir() {
                !(name.starts_with('.') || name == "node_modules" || name == "target")
            } else {
                true
            }
        });

    for entry in walker.flatten() {
        let p = entry.path();
        if !entry.file_type().is_file() || !is_supported_doc(p) {
            continue;
        }
        let Ok(rel_raw) = p.strip_prefix(workspace_root) else {
            continue;
        };
        let rel_str = rel_raw.to_string_lossy().replace('\\', "/");
        let Ok(rel) = validate_safe_rel_path(&rel_str) else {
            continue;
        };
        local_seen.insert(rel.clone());

        let Ok(content) = read_text_file(&p.to_string_lossy()) else {
            continue;
        };
        let sha = sha256_hex(content.as_bytes());
        let prev = state.files.get(&rel).cloned();
        if prev.as_ref().is_some_and(|m| m.base_sha256 == sha) {
            continue;
        }

        let up_resp = client
            .put(format!("{base_url}/api/v1/sync/files"))
            .bearer_auth(token)
            .json(&serde_json::json!({
                "rel_path": rel,
                "content_base64": base64::engine::general_purpose::STANDARD.encode(content.as_bytes()),
                "sha256": sha,
                "expected_rev": prev.as_ref().map(|m| m.remote_rev.clone()),
                "device_id": device_id,
            }))
            .send()
            .await
            .map_err(|e| format!("[IO_ERROR] 上传文件 {rel} 失败: {e}"))?;

        if up_resp.status() == reqwest::StatusCode::CONFLICT {
            // Remote changed concurrently during push -> fetch remote into conflict copy
            if let Ok(dl_url) = url::Url::parse_with_params(
                &format!("{base_url}/api/v1/sync/files"),
                &[("path", rel.as_str())],
            ) && let Ok(dl_resp) = client
                .get(dl_url)
                .bearer_auth(token)
                .header("X-Kerno-Device-Id", device_id)
                .send()
                .await
                && let Ok(dl) = dl_resp.json::<DownloadFileResponse>().await
                && let Ok(bytes) =
                    base64::engine::general_purpose::STANDARD.decode(&dl.content_base64)
                && let Ok(remote_text) = String::from_utf8(bytes)
            {
                let conflict_rel =
                    write_conflict_copy(workspace_root, &rel, device_name, &remote_text)?;
                report.conflicts.push(conflict_rel);
            }
            continue;
        }

        if up_resp.status().is_success()
            && let Ok(done) = up_resp.json::<UploadFileResponse>().await
        {
            report.pushed += 1;
            state.cursor = state.cursor.max(done.seq);
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: done.sha256,
                    remote_rev: done.rev,
                    last_synced_ms: now_ms(),
                },
            );
        }
    }

    // 4. Propagate local deletions as remote tombstones
    let deleted_locally: Vec<(String, String)> = state
        .files
        .iter()
        .filter(|(k, _)| !local_seen.contains(*k))
        .map(|(k, m)| (k.clone(), m.remote_rev.clone()))
        .collect();

    for (rel, expected_rev) in deleted_locally {
        let del_resp = client
            .delete(format!("{base_url}/api/v1/sync/files"))
            .bearer_auth(token)
            .json(&serde_json::json!({
                "rel_path": rel,
                "expected_rev": Some(expected_rev),
                "device_id": device_id,
            }))
            .send()
            .await;
        if let Ok(resp) = del_resp
            && resp.status().is_success()
        {
            report.deleted_remote += 1;
            state.files.remove(&rel);
        }
    }

    state.last_sync_ms = Some(now_ms());
    state.last_error = None;
    report.cursor = state.cursor;
    report.synced_at_ms = state.last_sync_ms.unwrap_or(0);

    let json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("[SAVE_FAILED] 序列化同步状态失败: {e}"))?;
    write_text_file(&state_file.to_string_lossy(), &json)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_sync_relative_paths_and_rejects_traversal() {
        assert_eq!(validate_safe_rel_path("notes/a.md").unwrap(), "notes/a.md");
        assert!(validate_safe_rel_path("../escape.md").is_err());
        assert!(validate_safe_rel_path("/abs/path.md").is_err());
        assert!(validate_safe_rel_path("sub\\..\\bad.md").is_err());
        assert!(validate_safe_rel_path(".git/HEAD").is_err());
    }
}
