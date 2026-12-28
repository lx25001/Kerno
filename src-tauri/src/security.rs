use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use url::Url;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct TrustedSession {
    pub workspace_root: Option<String>,
    pub open_files: Vec<String>,
}

#[derive(Debug, Default)]
struct AuthState {
    workspace_root: Option<PathBuf>,
    allowed_files: HashSet<PathBuf>,
    allowed_export_targets: HashSet<PathBuf>,
}

/// Centralized Rust-side authorization guard.
/// Every filesystem read/write/delete/search/git IPC command must validate paths through this guard.
pub struct AuthorizedPaths {
    state: Mutex<AuthState>,
    session_file: Option<PathBuf>,
}

/// Strips Windows `\\?\` verbatim prefix and normalizes path components for reliable comparison.
pub fn normalize_display_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    #[cfg(target_os = "windows")]
    let cleaned = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    #[cfg(not(target_os = "windows"))]
    let cleaned = raw.as_ref();

    PathBuf::from(cleaned)
}

/// Canonicalizes an existing path, or canonicalizes the nearest existing ancestor + remaining components.
/// Rejects any `..` component in raw path segments to block traversal.
pub fn resolve_canonical(path: &Path) -> Result<PathBuf, String> {
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err("禁止路径穿越 (..)".into());
        }
    }

    if path.exists() {
        let canon = fs::canonicalize(path).map_err(|e| format!("无法解析路径: {e}"))?;
        return Ok(normalize_display_path(&canon));
    }

    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path.to_path_buf();
    while !current.exists() {
        let Some(name) = current.file_name() else {
            return Err("目标路径的父目录不存在".into());
        };
        let name_str = name.to_string_lossy();
        if name_str == ".." || name_str == "." {
            return Err("路径包含非法相对段".into());
        }
        suffix.push(name.to_os_string());
        if !current.pop() {
            return Err("无效路径".into());
        }
    }

    let mut base = normalize_display_path(
        &fs::canonicalize(&current).map_err(|e| format!("无法解析父目录: {e}"))?,
    );
    for seg in suffix.into_iter().rev() {
        base.push(seg);
    }
    Ok(base)
}

fn path_key(path: &Path) -> String {
    let s = normalize_display_path(path).to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    {
        s.replace('/', "\\").to_ascii_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        s
    }
}

fn is_within_root(target: &Path, root: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let t = path_key(target);
        let r = path_key(root).trim_end_matches('\\').to_string();
        t == r || t.starts_with(&format!("{r}\\"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        target == root || target.starts_with(root)
    }
}

fn contains_path(set: &HashSet<PathBuf>, target: &Path) -> bool {
    let key = path_key(target);
    set.iter().any(|p| path_key(p) == key)
}

impl AuthorizedPaths {
    pub fn new(session_file: Option<PathBuf>) -> Self {
        let mut auth = AuthState::default();
        if let Some(ref sf) = session_file
            && let Ok(text) = fs::read_to_string(sf)
            && let Ok(session) = serde_json::from_str::<TrustedSession>(&text)
        {
            if let Some(ref root) = session.workspace_root
                && Path::new(root).is_dir()
                && let Ok(canon) = resolve_canonical(Path::new(root))
            {
                auth.workspace_root = Some(canon);
            }
            for f in session.open_files {
                if Path::new(&f).is_file()
                    && let Ok(canon) = resolve_canonical(Path::new(&f))
                {
                    auth.allowed_files.insert(canon);
                }
            }
        }

        Self {
            state: Mutex::new(auth),
            session_file,
        }
    }

    fn persist_locked(&self, guard: &AuthState) -> Result<(), String> {
        let Some(ref sf) = self.session_file else {
            return Ok(());
        };
        if let Some(parent) = sf.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("[SAVE_FAILED] 创建会话目录失败: {e}"))?;
        }
        let session = TrustedSession {
            workspace_root: guard
                .workspace_root
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            open_files: guard
                .allowed_files
                .iter()
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
        };
        let json = serde_json::to_string_pretty(&session)
            .map_err(|e| format!("[SAVE_FAILED] 序列化会话授权失败: {e}"))?;
        crate::workspace::write_text_file(&sf.to_string_lossy(), &json)
            .map_err(|e| format!("[SAVE_FAILED] 持久化会话授权失败: {e}"))
    }

    pub fn get_trusted_session(&self) -> TrustedSession {
        let Ok(guard) = self.state.lock() else {
            return TrustedSession::default();
        };
        TrustedSession {
            workspace_root: guard
                .workspace_root
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
            open_files: guard
                .allowed_files
                .iter()
                .filter(|p| p.is_file())
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
        }
    }

    pub fn authorize_workspace(&self, root: &Path) -> Result<PathBuf, String> {
        if !root.is_dir() {
            return Err("[INVALID_WORKSPACE] 目标不是有效目录".into());
        }
        let canon = resolve_canonical(root)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        guard.workspace_root = Some(canon.clone());
        self.persist_locked(&guard)?;
        Ok(canon)
    }

    pub fn authorize_file(&self, file: &Path) -> Result<PathBuf, String> {
        let canon = resolve_canonical(file)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        guard.allowed_files.insert(canon.clone());
        self.persist_locked(&guard)?;
        Ok(canon)
    }

    pub fn authorize_export_target(&self, file: &Path) -> Result<PathBuf, String> {
        let canon = resolve_canonical(file)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        guard.allowed_export_targets.insert(canon.clone());
        Ok(canon)
    }

    pub fn revoke_file(&self, file: &Path) -> Result<(), String> {
        let canon = resolve_canonical(file)?;
        let mut guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        let key = path_key(&canon);
        guard.allowed_files.retain(|p| path_key(p) != key);
        self.persist_locked(&guard)
    }

    pub fn verify_read(&self, raw_path: &str) -> Result<PathBuf, String> {
        let target = Path::new(raw_path);
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err("拒绝路径穿越访问".into());
            }
        }
        let canon = resolve_canonical(target)?;
        let guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;

        if let Some(ref root) = guard.workspace_root
            && is_within_root(&canon, root)
        {
            return Ok(canon);
        }
        if contains_path(&guard.allowed_files, &canon) {
            return Ok(canon);
        }
        Err("拒绝访问未授权路径".into())
    }

    pub fn verify_write(&self, raw_path: &str) -> Result<PathBuf, String> {
        let target = Path::new(raw_path);
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err("拒绝路径穿越写入".into());
            }
        }
        let canon = resolve_canonical(target)?;
        let guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;

        if let Some(ref root) = guard.workspace_root
            && is_within_root(&canon, root)
        {
            return Ok(canon);
        }
        if contains_path(&guard.allowed_files, &canon)
            || contains_path(&guard.allowed_export_targets, &canon)
        {
            return Ok(canon);
        }
        Err("拒绝写入未授权路径".into())
    }

    pub fn verify_workspace_dir(&self, raw_dir: &str) -> Result<PathBuf, String> {
        let target = Path::new(raw_dir);
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err("拒绝路径穿越访问目录".into());
            }
        }
        let canon = resolve_canonical(target)?;
        let guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        if let Some(ref root) = guard.workspace_root
            && is_within_root(&canon, root)
        {
            return Ok(canon);
        }
        Err("拒绝访问未授权目录".into())
    }

    /// Strict verification for delete: only allows deleting entries strictly inside workspace_root
    /// (and NEVER allows deleting workspace_root itself!).
    pub fn verify_delete(&self, raw_path: &str) -> Result<PathBuf, String> {
        let target = Path::new(raw_path);
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err("拒绝路径穿越删除".into());
            }
        }
        let canon = resolve_canonical(target)?;
        let guard = self
            .state
            .lock()
            .map_err(|_| "权限状态锁异常".to_string())?;
        if let Some(ref root) = guard.workspace_root {
            if path_key(&canon) == path_key(root) {
                return Err("禁止删除工作区根目录".into());
            }
            if is_within_root(&canon, root) {
                return Ok(canon);
            }
        }
        Err("拒绝删除未授权路径".into())
    }
}

/// Strictly validates external URLs against protocol whitelist and shell-injection characters.
pub fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("链接不能为空".into());
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("链接包含非法控制字符".into());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "无效的 URL 格式".to_string())?;
    match parsed.scheme() {
        "http" | "https" => {
            if parsed.host_str().is_none() {
                return Err("URL 缺少有效主机名".into());
            }
        }
        "mailto" => {}
        _ => return Err("仅允许打开 http / https / mailto 链接".into()),
    }
    Ok(parsed.as_str().to_string())
}

/// Opens a validated external URL using OS-native APIs without invoking cmd.exe / shell.
pub fn open_url_safely(raw_url: &str) -> Result<(), String> {
    let safe_url = validate_external_url(raw_url)?;

    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let target: Vec<u16> = OsStr::new(&safe_url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY: Both wide strings are null-terminated and live across the synchronous ShellExecuteW call.
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if rc <= 32 {
            return Err(format!("系统无法打开链接 (ShellExecuteW code: {rc})"));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["--", &safe_url])
            .spawn()
            .map_err(|e| format!("打开链接失败: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| format!("打开链接失败: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_sec_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kerno-sec-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn blocks_arbitrary_path_read_write_and_delete() {
        let ws = temp_sec_dir("ws");
        let outside = temp_sec_dir("outside");
        let secret = outside.join("secret.md");
        fs::write(&secret, "top secret").unwrap();
        let inside = ws.join("note.md");
        fs::write(&inside, "ok").unwrap();

        let guard = AuthorizedPaths::new(None);
        guard.authorize_workspace(&ws).unwrap();

        // Inside workspace allowed
        assert!(guard.verify_read(&inside.to_string_lossy()).is_ok());
        assert!(guard.verify_write(&inside.to_string_lossy()).is_ok());
        assert!(guard.verify_delete(&inside.to_string_lossy()).is_ok());

        // Outside workspace rejected
        assert!(guard.verify_read(&secret.to_string_lossy()).is_err());
        assert!(guard.verify_write(&secret.to_string_lossy()).is_err());
        assert!(guard.verify_delete(&secret.to_string_lossy()).is_err());

        // Deleting workspace root itself rejected
        assert!(guard.verify_delete(&ws.to_string_lossy()).is_err());

        // Path traversal rejected
        let traversal = format!("{}\\..\\outside\\secret.md", ws.to_string_lossy());
        assert!(guard.verify_read(&traversal).is_err());
        assert!(guard.verify_delete(&traversal).is_err());

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn blocks_symlink_escape_outside_workspace() {
        let ws = temp_sec_dir("sym-ws");
        let outside = temp_sec_dir("sym-outside");
        let secret = outside.join("secret.txt");
        fs::write(&secret, "sensitive").unwrap();

        let link = ws.join("escape.md");
        #[cfg(target_os = "windows")]
        let created = std::os::windows::fs::symlink_file(&secret, &link).is_ok();
        #[cfg(unix)]
        let created = std::os::unix::fs::symlink(&secret, &link).is_ok();

        if created {
            let guard = AuthorizedPaths::new(None);
            guard.authorize_workspace(&ws).unwrap();
            // Even though link sits inside ws, canonicalize resolves to outside -> MUST BE BLOCKED
            assert!(guard.verify_read(&link.to_string_lossy()).is_err());
            assert!(guard.verify_write(&link.to_string_lossy()).is_err());
            assert!(guard.verify_delete(&link.to_string_lossy()).is_err());
        }

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn validates_external_urls_and_rejects_dangerous_schemes() {
        assert!(validate_external_url("https://github.com/lx25001/Kerno").is_ok());
        assert!(validate_external_url("mailto:test@example.com").is_ok());
        // Dangerous schemes rejected
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_external_url("cmd://calc").is_err());
        // Control chars / CRLF injection rejected
        assert!(validate_external_url("https://example.com/\r\ncalc.exe").is_err());
        // Special shell chars in query are canonically encoded and never passed to cmd.exe
        let encoded = validate_external_url("https://example.com/?q=1&calc.exe|whoami").unwrap();
        assert!(encoded.starts_with("https://example.com/"));
    }

    #[test]
    fn reports_session_persistence_failure_instead_of_swallowing() {
        let dir = temp_sec_dir("persist-fail");
        let ws = dir.join("ws");
        fs::create_dir_all(&ws).unwrap();
        // Point session_file at an existing directory so atomic write must fail
        let bad_session_path = dir.join("session_as_dir");
        fs::create_dir_all(&bad_session_path).unwrap();

        let guard = AuthorizedPaths::new(Some(bad_session_path));
        let res = guard.authorize_workspace(&ws);
        assert!(
            res.is_err(),
            "persistence failure must be surfaced, not swallowed"
        );
        assert!(res.unwrap_err().contains("SAVE_FAILED"));

        let _ = fs::remove_dir_all(&dir);
    }
}
