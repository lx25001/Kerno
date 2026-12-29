use crate::sync_crypto::{decrypt_payload, encrypt_payload, generate_nonce_hex};
use crate::workspace::{delete_entry, is_supported_doc, write_bytes_atomic, write_text_file};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
#[cfg(unix)]
use std::fs::OpenOptions;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use walkdir::WalkDir;

pub const DEFAULT_SYNC_SERVER_URL: &str = "http://106.75.8.157:8787";

const CHUNK_UPLOAD_THRESHOLD: usize = 256 * 1024; // 256 KiB
const MAX_SYNC_FILE_BYTES: u64 = 16 * 1024 * 1024; // 16 MiB

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPublicConfig {
    pub enabled: bool,
    pub server_url: String,
    pub device_id: String,
    pub device_name: String,
    pub has_token: bool,
    pub has_e2ee: bool,
    pub last_sync_ms: Option<u64>,
    pub last_error: Option<String>,
    pub tracked_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncDeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub revoked: bool,
    pub registered_at_ms: u64,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StoredCredentials {
    enabled: bool,
    server_url: String,
    token: String,
    device_id: String,
    device_name: String,
    #[serde(default)]
    e2ee_passphrase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SyncedFileMeta {
    rel_path: String,
    /// SHA-256 of the local plaintext file bytes.
    base_sha256: String,
    /// SHA-256 of the remote wire bytes (equals ciphertext SHA-256 when E2EE is enabled).
    #[serde(default)]
    remote_sha256: Option<String>,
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

#[derive(Debug, Deserialize)]
struct ChunkUploadInitResponse {
    upload_id: String,
    received_chunks: Vec<usize>,
}

#[derive(Debug, Deserialize)]
struct DeviceListResponse {
    devices: Vec<SyncDeviceInfo>,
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

fn with_auth_headers(
    req: reqwest::RequestBuilder,
    token: &str,
    device_id: &str,
) -> reqwest::RequestBuilder {
    req.bearer_auth(token)
        .header("X-Kerno-Device-Id", device_id)
        .header("X-Kerno-Timestamp", now_ms().to_string())
        .header("X-Kerno-Nonce", generate_nonce_hex())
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
        server_url: DEFAULT_SYNC_SERVER_URL.into(),
        token: String::new(),
        device_id: generate_device_id(),
        device_name: format!("Kerno-{}", std::env::consts::OS),
        e2ee_passphrase: String::new(),
    }
}

fn generate_device_id() -> String {
    format!("kerno-{}-{}", std::env::consts::OS, now_ms())
}

pub fn is_supported_sync_asset(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp"
    )
}

fn is_syncable_file(path: &Path) -> bool {
    is_supported_doc(path) || is_supported_sync_asset(path)
}

fn read_sync_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let meta =
        fs::symlink_metadata(path).map_err(|e| format!("[IO_ERROR] 读取文件元数据失败: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("[UNAUTHORIZED] 同步拒绝跟随符号链接".into());
    }
    if meta.len() > MAX_SYNC_FILE_BYTES {
        return Err(format!(
            "[INVALID_INPUT] 文件超过同步体积上限 ({} MiB)",
            MAX_SYNC_FILE_BYTES / (1024 * 1024)
        ));
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|e| format!("[IO_ERROR] 打开同步文件失败: {e}"))?;
        let mut buf = Vec::with_capacity(meta.len() as usize);
        f.read_to_end(&mut buf)
            .map_err(|e| format!("[IO_ERROR] 读取同步文件失败: {e}"))?;
        Ok(buf)
    }
    #[cfg(not(unix))]
    {
        fs::read(path).map_err(|e| format!("[IO_ERROR] 读取同步文件失败: {e}"))
    }
}

fn write_sync_bytes_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err("[UNAUTHORIZED] 拒绝写入符号链接目标".into());
    }
    write_bytes_atomic(path, data)
}

pub async fn test_sync_connection(
    server_url: &str,
    token_override: Option<&str>,
) -> Result<String, String> {
    let clean_url = server_url.trim().trim_end_matches('/');
    if !clean_url.starts_with("http://") && !clean_url.starts_with("https://") {
        return Err("[INVALID_INPUT] 同步服务器地址必须以 http:// 或 https:// 开头".into());
    }
    let creds = load_credentials();
    let token = token_override
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(creds.token.as_str());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("[IO_ERROR] 初始化 HTTP 客户端失败: {e}"))?;

    let health_resp = client
        .get(format!("{clean_url}/api/v1/health"))
        .send()
        .await
        .map_err(|e| format!("[IO_ERROR] 无法连接同步服务器 {clean_url}: {e}"))?;
    if !health_resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 服务器健康检查失败: HTTP {}",
            health_resp.status()
        ));
    }
    let health_json: serde_json::Value = health_resp
        .json()
        .await
        .map_err(|e| format!("[CORRUPT_DATA] 服务器响应非合法 JSON: {e}"))?;
    let ver = health_json
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");

    if token.is_empty() {
        return Ok(format!(
            "服务器在线 (kerno-sync-server v{ver})，请填写访问令牌以完成鉴权"
        ));
    }

    let auth_resp = with_auth_headers(
        client.get(format!("{clean_url}/api/v1/devices")),
        token,
        &creds.device_id,
    )
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 鉴权校验请求失败: {e}"))?;

    if auth_resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("[UNAUTHORIZED] 服务器在线，但访问令牌无效 (401)".into());
    }
    if auth_resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Err("[UNAUTHORIZED] 当前设备已被撤销权限或触发防重放 (403)".into());
    }
    if !auth_resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 鉴权校验失败: HTTP {}",
            auth_resp.status()
        ));
    }

    Ok(format!(
        "连接成功 · kerno-sync-server v{ver} (鉴权与防重放通过)"
    ))
}

pub fn save_sync_config(
    enabled: bool,
    server_url: String,
    token: Option<String>,
    device_name: String,
    e2ee_passphrase: Option<String>,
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
    if let Some(pass) = e2ee_passphrase {
        // Explicit empty string clears E2EE; non-empty updates passphrase.
        creds.e2ee_passphrase = pass.trim().to_string();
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
        has_e2ee: !creds.e2ee_passphrase.is_empty(),
        last_sync_ms: st.last_sync_ms,
        last_error: st.last_error,
        tracked_files: st.files.len(),
    }
}

pub async fn list_sync_devices() -> Result<Vec<SyncDeviceInfo>, String> {
    let creds = load_credentials();
    if creds.token.is_empty() {
        return Err("[UNAUTHORIZED] 缺少同步访问令牌 (Bearer Token)".into());
    }
    let base_url = creds.server_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("[IO_ERROR] 初始化同步 HTTP 客户端失败: {e}"))?;

    let resp = with_auth_headers(
        client.get(format!("{base_url}/api/v1/devices")),
        &creds.token,
        &creds.device_id,
    )
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 获取同步设备列表失败: {e}"))?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("[UNAUTHORIZED] 同步令牌无效 (401)".into());
    }
    if !resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 获取同步设备列表失败: HTTP {}",
            resp.status()
        ));
    }
    let parsed: DeviceListResponse = resp
        .json()
        .await
        .map_err(|e| format!("[CORRUPT_DATA] 解析同步设备列表失败: {e}"))?;
    Ok(parsed.devices)
}

pub async fn revoke_sync_device(target_device_id: &str) -> Result<(), String> {
    let clean = target_device_id.trim();
    if clean.is_empty() {
        return Err("[INVALID_INPUT] 设备 ID 不能为空".into());
    }
    let creds = load_credentials();
    if creds.token.is_empty() {
        return Err("[UNAUTHORIZED] 缺少同步访问令牌 (Bearer Token)".into());
    }
    let base_url = creds.server_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| format!("[IO_ERROR] 初始化同步 HTTP 客户端失败: {e}"))?;

    let resp = with_auth_headers(
        client.post(format!("{base_url}/api/v1/devices/revoke")),
        &creds.token,
        &creds.device_id,
    )
    .json(&serde_json::json!({ "device_id": clean }))
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 撤销同步设备失败: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("[IO_ERROR] 撤销设备失败: HTTP {}", resp.status()));
    }
    Ok(())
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

fn write_conflict_bytes(
    workspace_root: &Path,
    rel_path: &str,
    device_name: &str,
    content: &[u8],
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
    write_sync_bytes_atomic(&full, content)?;
    Ok(conflict_rel)
}

enum PushOutcome {
    Uploaded(UploadFileResponse),
    Conflict,
}

#[allow(clippy::too_many_arguments)]
async fn upload_payload(
    client: &reqwest::Client,
    base_url: &str,
    token: &str,
    device_id: &str,
    rel: &str,
    wire_bytes: &[u8],
    wire_sha: &str,
    expected_rev: Option<&str>,
) -> Result<PushOutcome, String> {
    if wire_bytes.len() <= CHUNK_UPLOAD_THRESHOLD {
        let resp = with_auth_headers(
            client.put(format!("{base_url}/api/v1/sync/files")),
            token,
            device_id,
        )
        .json(&serde_json::json!({
            "rel_path": rel,
            "content_base64": base64::engine::general_purpose::STANDARD.encode(wire_bytes),
            "sha256": wire_sha,
            "expected_rev": expected_rev,
            "device_id": device_id,
        }))
        .send()
        .await
        .map_err(|e| format!("[IO_ERROR] 上传文件 {rel} 失败: {e}"))?;

        if resp.status() == reqwest::StatusCode::CONFLICT {
            return Ok(PushOutcome::Conflict);
        }
        if !resp.status().is_success() {
            return Err(format!(
                "[IO_ERROR] 上传文件 {rel} 失败: HTTP {}",
                resp.status()
            ));
        }
        let done: UploadFileResponse = resp
            .json()
            .await
            .map_err(|e| format!("[CORRUPT_DATA] 解析上传响应失败: {e}"))?;
        return Ok(PushOutcome::Uploaded(done));
    }

    // Resumable chunked upload for payloads > 256 KiB
    let chunks: Vec<&[u8]> = wire_bytes.chunks(CHUNK_UPLOAD_THRESHOLD).collect();
    let init_resp = with_auth_headers(
        client.post(format!("{base_url}/api/v1/sync/uploads/init")),
        token,
        device_id,
    )
    .json(&serde_json::json!({
        "rel_path": rel,
        "total_chunks": chunks.len(),
        "expected_sha256": wire_sha,
        "expected_rev": expected_rev,
        "device_id": device_id,
    }))
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 初始化分块上传 {rel} 失败: {e}"))?;

    if !init_resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 初始化分块上传 {rel} 失败: HTTP {}",
            init_resp.status()
        ));
    }
    let init_data: ChunkUploadInitResponse = init_resp
        .json()
        .await
        .map_err(|e| format!("[CORRUPT_DATA] 解析分块初始化响应失败: {e}"))?;
    let received: HashSet<usize> = init_data.received_chunks.into_iter().collect();

    for (idx, chunk) in chunks.iter().enumerate() {
        if received.contains(&idx) {
            continue;
        }
        let part_resp = with_auth_headers(
            client.put(format!("{base_url}/api/v1/sync/uploads/chunk")),
            token,
            device_id,
        )
        .json(&serde_json::json!({
            "upload_id": init_data.upload_id,
            "index": idx,
            "chunk_base64": base64::engine::general_purpose::STANDARD.encode(chunk),
            "chunk_sha256": sha256_hex(chunk),
            "device_id": device_id,
        }))
        .send()
        .await
        .map_err(|e| format!("[IO_ERROR] 上传分块 {rel}#{idx} 失败: {e}"))?;

        if !part_resp.status().is_success() {
            return Err(format!(
                "[IO_ERROR] 上传分块 {rel}#{idx} 失败: HTTP {}",
                part_resp.status()
            ));
        }
    }

    let commit_resp = with_auth_headers(
        client.post(format!("{base_url}/api/v1/sync/uploads/commit")),
        token,
        device_id,
    )
    .json(&serde_json::json!({
        "upload_id": init_data.upload_id,
        "device_id": device_id,
    }))
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 提交分块上传 {rel} 失败: {e}"))?;

    if commit_resp.status() == reqwest::StatusCode::CONFLICT {
        return Ok(PushOutcome::Conflict);
    }
    if !commit_resp.status().is_success() {
        return Err(format!(
            "[IO_ERROR] 提交分块上传 {rel} 失败: HTTP {}",
            commit_resp.status()
        ));
    }
    let done: UploadFileResponse = commit_resp
        .json()
        .await
        .map_err(|e| format!("[CORRUPT_DATA] 解析分块提交响应失败: {e}"))?;
    Ok(PushOutcome::Uploaded(done))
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
        &creds.e2ee_passphrase,
    )
    .await
}

/// Executes a full 3-way bi-directional sync cycle against a Kerno Sync Server,
/// supporting E2EE (AES-256-GCM), binary assets, resumable chunked uploads, and anti-replay headers.
pub async fn run_sync_cycle(
    workspace_root: &Path,
    state_file: &Path,
    server_url: &str,
    token: &str,
    device_id: &str,
    device_name: &str,
    e2ee_passphrase: &str,
) -> Result<SyncReport, String> {
    let base_url = server_url.trim_end_matches('/');
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("[IO_ERROR] 初始化同步 HTTP 客户端失败: {e}"))?;

    let mut state: SyncStateFile = fs::read_to_string(state_file)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();

    // 1. Register / heartbeat device
    let _ = with_auth_headers(
        client.post(format!("{base_url}/api/v1/devices/register")),
        token,
        device_id,
    )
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
    let feed_resp = with_auth_headers(
        client.get(format!(
            "{base_url}/api/v1/sync/changes?since={}",
            state.cursor
        )),
        token,
        device_id,
    )
    .send()
    .await
    .map_err(|e| format!("[IO_ERROR] 连接 Kerno Sync 服务器失败: {e}"))?;

    if feed_resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("[UNAUTHORIZED] 同步令牌无效 (401)".into());
    }
    if feed_resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Err("[UNAUTHORIZED] 当前设备已被撤销同步权限或触发重放保护 (403)".into());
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
        let local_bytes = if local_path.is_file() {
            read_sync_bytes(&local_path).ok()
        } else {
            None
        };
        let local_sha = local_bytes.as_ref().map(|b| sha256_hex(b));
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

        // Fast-path skip if we already synced this exact remote wire checksum (works with E2EE!)
        if let Some(meta) = &prev_meta
            && (meta.remote_sha256.as_deref() == Some(ch.sha256.as_str())
                || local_sha.as_deref() == Some(ch.sha256.as_str()))
        {
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: meta.base_sha256.clone(),
                    remote_sha256: Some(ch.sha256),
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
        let dl_resp = with_auth_headers(client.get(dl_url), token, device_id)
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
        let wire_bytes = base64::engine::general_purpose::STANDARD
            .decode(&dl.content_base64)
            .map_err(|e| format!("[CORRUPT_DATA] 解码远端文件失败: {e}"))?;
        if sha256_hex(&wire_bytes) != dl.sha256 {
            return Err(format!("[CORRUPT_DATA] 文件 {rel} 远端校验和不匹配"));
        }
        let plain_bytes = decrypt_payload(&wire_bytes, e2ee_passphrase)?;
        let plain_sha = sha256_hex(&plain_bytes);

        if local_sha.as_deref() == Some(plain_sha.as_str()) {
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: plain_sha,
                    remote_sha256: Some(dl.sha256),
                    remote_rev: dl.rev,
                    last_synced_ms: now_ms(),
                },
            );
            continue;
        }

        if local_dirty {
            // 3-way conflict: NEVER overwrite local edits; save remote version as conflict copy
            let conflict_rel =
                write_conflict_bytes(workspace_root, &rel, device_name, &plain_bytes)?;
            report.conflicts.push(conflict_rel);
        } else {
            write_sync_bytes_atomic(&local_path, &plain_bytes)?;
            report.pulled += 1;
            state.files.insert(
                rel.clone(),
                SyncedFileMeta {
                    rel_path: rel,
                    base_sha256: plain_sha,
                    remote_sha256: Some(dl.sha256),
                    remote_rev: dl.rev,
                    last_synced_ms: now_ms(),
                },
            );
        }
    }
    state.cursor = feed.cursor.max(state.cursor);

    // 3. Scan local workspace (no-follow symlinks) for Markdown docs & image assets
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
        if !entry.file_type().is_file() || !is_syncable_file(p) {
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

        let Ok(plain_bytes) = read_sync_bytes(p) else {
            continue;
        };
        let plain_sha = sha256_hex(&plain_bytes);
        let prev = state.files.get(&rel).cloned();
        if prev.as_ref().is_some_and(|m| m.base_sha256 == plain_sha) {
            continue;
        }

        let wire_bytes = encrypt_payload(&plain_bytes, e2ee_passphrase)?;
        let wire_sha = sha256_hex(&wire_bytes);

        match upload_payload(
            &client,
            base_url,
            token,
            device_id,
            &rel,
            &wire_bytes,
            &wire_sha,
            prev.as_ref().map(|m| m.remote_rev.as_str()),
        )
        .await?
        {
            PushOutcome::Conflict => {
                if let Ok(dl_url) = url::Url::parse_with_params(
                    &format!("{base_url}/api/v1/sync/files"),
                    &[("path", rel.as_str())],
                ) && let Ok(dl_resp) = with_auth_headers(client.get(dl_url), token, device_id)
                    .send()
                    .await
                    && let Ok(dl) = dl_resp.json::<DownloadFileResponse>().await
                    && let Ok(raw) =
                        base64::engine::general_purpose::STANDARD.decode(&dl.content_base64)
                    && let Ok(remote_plain) = decrypt_payload(&raw, e2ee_passphrase)
                {
                    let conflict_rel =
                        write_conflict_bytes(workspace_root, &rel, device_name, &remote_plain)?;
                    report.conflicts.push(conflict_rel);
                }
            }
            PushOutcome::Uploaded(done) => {
                report.pushed += 1;
                state.cursor = state.cursor.max(done.seq);
                state.files.insert(
                    rel.clone(),
                    SyncedFileMeta {
                        rel_path: rel,
                        base_sha256: plain_sha,
                        remote_sha256: Some(done.sha256),
                        remote_rev: done.rev,
                        last_synced_ms: now_ms(),
                    },
                );
            }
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
        let del_resp = with_auth_headers(
            client.delete(format!("{base_url}/api/v1/sync/files")),
            token,
            device_id,
        )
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
        assert_eq!(
            validate_safe_rel_path("assets/cover.png").unwrap(),
            "assets/cover.png"
        );
        assert!(validate_safe_rel_path("../escape.md").is_err());
        assert!(validate_safe_rel_path("/abs/path.md").is_err());
        assert!(validate_safe_rel_path("sub\\..\\bad.md").is_err());
        assert!(validate_safe_rel_path(".git/HEAD").is_err());
    }

    #[test]
    fn recognizes_syncable_docs_and_binary_assets() {
        assert!(is_syncable_file(Path::new("notes/hello.md")));
        assert!(is_syncable_file(Path::new("assets/shot.png")));
        assert!(is_syncable_file(Path::new("assets/photo.JPG")));
        assert!(is_syncable_file(Path::new("assets/banner.webp")));
        assert!(!is_syncable_file(Path::new("bin/app.exe")));
        assert!(!is_syncable_file(Path::new("secret.key")));
    }

    #[test]
    fn atomic_binary_write_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("kerno_sync_bin_{}", now_ms()));
        let target = dir.join("assets").join("demo.png");
        let payload = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
        write_sync_bytes_atomic(&target, &payload).unwrap();
        let read_back = read_sync_bytes(&target).unwrap();
        assert_eq!(read_back, payload);
        let _ = fs::remove_dir_all(&dir);
    }
}
