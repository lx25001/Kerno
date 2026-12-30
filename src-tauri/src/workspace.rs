use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
#[cfg(unix)]
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<FileNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceScanReport {
    pub nodes: Vec<FileNode>,
    pub truncated: bool,
    pub skipped_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchMatch {
    pub path: String,
    pub name: String,
    pub line: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlatformInfo {
    pub os: String,
    pub version: String,
}

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".idea",
    ".vscode",
    ".DS_Store",
];

pub const DEFAULT_MAX_SCAN_ENTRIES: usize = 10_000;
pub const DEFAULT_MAX_SCAN_DURATION: Duration = Duration::from_secs(3);

/// Per-path write lock table so concurrent saves to the same target file are serialized.
fn path_write_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let table = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = crate::security::normalize_display_path(path);
    let mut guard = table.lock().unwrap_or_else(|e| e.into_inner());
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

pub fn is_supported_doc(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdwn" | "txt" | "mdx"
    )
}

fn should_skip_dir(name: &str) -> bool {
    IGNORED_DIRS.contains(&name) || (name.starts_with('.') && name.len() > 1)
}

pub fn list_workspace_tree(root: &Path, max_depth: usize) -> Result<Vec<FileNode>, String> {
    let report = list_workspace_tree_with_limits(
        root,
        max_depth,
        DEFAULT_MAX_SCAN_ENTRIES,
        DEFAULT_MAX_SCAN_DURATION,
    )?;
    Ok(report.nodes)
}

pub fn list_workspace_tree_with_limits(
    root: &Path,
    max_depth: usize,
    max_entries: usize,
    max_duration: Duration,
) -> Result<WorkspaceScanReport, String> {
    let mut ctx = ScanContext {
        max_depth,
        max_entries,
        scanned: 0,
        truncated: false,
        deadline: Instant::now() + max_duration,
        visited_dirs: HashSet::new(),
        skipped_errors: Vec::new(),
    };
    let nodes = build_tree(root, 0, &mut ctx)?;
    Ok(WorkspaceScanReport {
        nodes,
        truncated: ctx.truncated,
        skipped_errors: ctx.skipped_errors,
    })
}

struct ScanContext {
    max_depth: usize,
    max_entries: usize,
    scanned: usize,
    truncated: bool,
    deadline: Instant,
    visited_dirs: HashSet<DirIdentity>,
    skipped_errors: Vec<String>,
}

#[derive(Hash, Eq, PartialEq)]
enum DirIdentity {
    #[cfg(unix)]
    Unix { dev: u64, ino: u64 },
    #[cfg(not(unix))]
    Path(PathBuf),
}

fn dir_identity(path: &Path, meta: &fs::Metadata) -> DirIdentity {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        DirIdentity::Unix {
            dev: meta.dev(),
            ino: meta.ino(),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        DirIdentity::Path(path.to_path_buf())
    }
}

/// Safely scans a workspace directory without following symlinks by default.
/// Enforces max depth, max entry count, scan deadline, cycle detection, and records permission errors.
fn build_tree(dir: &Path, depth: usize, ctx: &mut ScanContext) -> Result<Vec<FileNode>, String> {
    if depth > ctx.max_depth {
        return Ok(Vec::new());
    }
    if Instant::now() > ctx.deadline || ctx.scanned >= ctx.max_entries {
        ctx.truncated = true;
        return Ok(Vec::new());
    }

    let dir_meta = fs::symlink_metadata(dir)
        .map_err(|e| format!("[PERMISSION_DENIED] 无法访问目录 {}: {e}", dir.display()))?;
    if depth > 0 && dir_meta.file_type().is_symlink() {
        return Ok(Vec::new());
    }
    let id = dir_identity(dir, &dir_meta);
    if !ctx.visited_dirs.insert(id) {
        return Ok(Vec::new());
    }

    let entries = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            let msg = format!("跳过无权限或无法读取的目录 {}: {e}", dir.display());
            if depth == 0 {
                return Err(format!("[PERMISSION_DENIED] {msg}"));
            }
            ctx.skipped_errors.push(msg);
            return Ok(Vec::new());
        }
    };

    let mut dirs_vec = Vec::new();
    let mut files_vec = Vec::new();

    for entry_res in entries {
        if Instant::now() > ctx.deadline || ctx.scanned >= ctx.max_entries {
            ctx.truncated = true;
            break;
        }
        let entry = match entry_res {
            Ok(e) => e,
            Err(e) => {
                ctx.skipped_errors
                    .push(format!("读取目录项失败 ({}): {e}", dir.display()));
                continue;
            }
        };
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        // Use symlink_metadata so symlinks are NEVER followed by default (prevents escape & cycles)
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                ctx.skipped_errors
                    .push(format!("无法读取条目元数据 {}: {e}", path.display()));
                continue;
            }
        };

        if meta.file_type().is_symlink() {
            continue;
        }

        ctx.scanned += 1;
        if meta.is_dir() {
            if should_skip_dir(&name) {
                continue;
            }
            let children = build_tree(&path, depth + 1, ctx)?;
            dirs_vec.push(FileNode {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir: true,
                children,
            });
        } else if meta.is_file() && is_supported_doc(&path) {
            files_vec.push(FileNode {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir: false,
                children: Vec::new(),
            });
        }
    }

    dirs_vec.sort_by_key(|a| a.name.to_lowercase());
    files_vec.sort_by_key(|a| a.name.to_lowercase());
    dirs_vec.extend(files_vec);
    Ok(dirs_vec)
}

/// Decodes text bytes supporting UTF-8 (with or without BOM), UTF-16 LE/BE (with BOM),
/// and GB18030/GBK (common on Chinese Windows `.txt` files), while rejecting binary files.
fn decode_text_bytes(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Ok(String::new());
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF])
        && let Ok(s) = std::str::from_utf8(rest)
    {
        return Ok(s.to_string());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let (decoded, had_errors) = encoding_rs::UTF_16LE.decode_with_bom_removal(bytes);
        if !had_errors {
            return Ok(decoded.into_owned());
        }
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (decoded, had_errors) = encoding_rs::UTF_16BE.decode_with_bom_removal(bytes);
        if !had_errors {
            return Ok(decoded.into_owned());
        }
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_string());
    }

    // Reject obvious binary files (NUL byte in the first 8 KiB without UTF-16 BOM)
    let probe_len = bytes.len().min(8192);
    if bytes[..probe_len].contains(&0) {
        return Err("[CORRUPT_DATA] 该文件看起来是二进制文件，无法作为纯文本打开".into());
    }

    // Fallback to GB18030 (superset of GBK / GB2312, standard on Chinese Windows .txt files)
    if let Some(decoded) =
        encoding_rs::GB18030.decode_without_bom_handling_and_without_replacement(bytes)
    {
        return Ok(decoded.into_owned());
    }

    Err(
        "[CORRUPT_DATA] 无法识别文件编码（已尝试 UTF-8、UTF-16 与 GB18030/GBK），请确认文件为纯文本格式"
            .into(),
    )
}

/// Reads text safely using `O_NOFOLLOW` on Unix to prevent TOCTOU symlink substitution.
/// Automatically handles UTF-8, UTF-16 (BOM), and GB18030/GBK encoded `.txt`/`.md` files.
pub fn read_text_file(path: &str) -> Result<String, String> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("[NOT_FOUND] 文件不存在: {e}")
        } else if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!("[PERMISSION_DENIED] 无权限读取文件: {e}")
        } else {
            format!("[IO_ERROR] 读取文件失败: {e}")
        }
    })?;
    let meta = file
        .metadata()
        .map_err(|e| format!("[IO_ERROR] 无法读取文件元数据: {e}"))?;
    if !meta.is_file() {
        return Err("[INVALID_INPUT] 目标不是普通文件".into());
    }
    let mut raw = Vec::new();
    file.read_to_end(&mut raw)
        .map_err(|e| format!("[IO_ERROR] 读取文件内容失败: {e}"))?;
    decode_text_bytes(&raw)
}

/// Returns a file's last-modified timestamp in milliseconds since UNIX_EPOCH (if readable).
pub fn file_mtime_ms(path: &Path) -> Option<u64> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(dur.as_millis()).ok()
}

/// Atomically writes UTF-8 text to disk with per-path serialization:
/// 1) Acquires a per-path write lock to prevent concurrent writer races,
/// 2) Writes to a unique sibling temp file (`O_NOFOLLOW` + `create_new`),
/// 3) Preserves existing Unix file permissions when overwriting,
/// 4) Flushes and `sync_all()`s file data to storage,
/// 5) Atomically replaces the target (`MoveFileExW` on Windows, `fs::rename` + parent dir `sync_all()` on Unix).
///
/// If any step fails, the temp file is cleaned up and the original file remains intact.
pub fn write_text_file(path: &str, content: &str) -> Result<(), String> {
    write_bytes_atomic(Path::new(path), content.as_bytes())
}

/// Atomically writes arbitrary bytes to disk with per-path serialization and cross-platform replace
/// (`MoveFileExW` on Windows, `fs::rename` + parent dir `sync_all()` on Unix).
pub fn write_bytes_atomic(target: &Path, content: &[u8]) -> Result<(), String> {
    let lock = path_write_lock(target);
    let _write_guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.exists() {
        fs::create_dir_all(parent).map_err(|e| format!("[SAVE_FAILED] 创建父目录失败: {e}"))?;
    }

    let existing_perms = fs::symlink_metadata(target)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.permissions());

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let tid = format!("{:?}", std::thread::current().id())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>();
    let tmp_name = format!(".kerno-tmp-{pid}-{tid}-{nanos}");
    let tmp_path = parent.join(tmp_name);

    let write_res: Result<(), String> = (|| {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = opts
            .open(&tmp_path)
            .map_err(|e| format!("[SAVE_FAILED] 创建临时保存文件失败: {e}"))?;
        if let Some(perms) = existing_perms {
            let _ = file.set_permissions(perms);
        }
        file.write_all(content)
            .map_err(|e| format!("[SAVE_FAILED] 写入临时文件失败: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("[SAVE_FAILED] 同步文件数据到磁盘失败: {e}"))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = atomic_replace(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    #[cfg(unix)]
    if let Ok(dir_handle) = File::open(parent) {
        let _ = dir_handle.sync_all();
    }

    Ok(())
}

#[cfg(target_os = "windows")]
fn atomic_replace(src: &Path, dst: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let src_w: Vec<u16> = src
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let dst_w: Vec<u16> = dst
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Null-terminated UTF-16 buffers live across the synchronous Win32 API call.
    let ok = unsafe {
        MoveFileExW(
            src_w.as_ptr(),
            dst_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        let os_err = std::io::Error::last_os_error();
        return Err(format!(
            "[FILE_LOCKED] 原子替换文件失败（文件可能被其他程序占用）: {os_err}"
        ));
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn atomic_replace(src: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(src, dst).map_err(|e| format!("[SAVE_FAILED] 原子替换文件失败: {e}"))
}

fn validate_single_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("[INVALID_INPUT] 名称不能为空".into());
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("[INVALID_INPUT] 名称不能包含路径分隔符或 ..".into());
    }
    Ok(trimmed.to_string())
}

pub fn create_new_file(dir: &str, file_name: &str) -> Result<String, String> {
    let trimmed = validate_single_name(file_name)?;
    let normalized = if trimmed.contains('.') {
        trimmed
    } else {
        format!("{trimmed}.md")
    };
    let full: PathBuf = Path::new(dir).join(normalized);
    if full.exists() {
        return Err("[INVALID_INPUT] 同名文件已存在".into());
    }
    write_text_file(&full.to_string_lossy(), "")?;
    Ok(full.to_string_lossy().to_string())
}

pub fn create_new_folder(dir: &str, folder_name: &str) -> Result<String, String> {
    let trimmed = validate_single_name(folder_name)?;
    let full: PathBuf = Path::new(dir).join(trimmed);
    if full.exists() {
        return Err("[INVALID_INPUT] 同名文件夹已存在".into());
    }
    fs::create_dir_all(&full).map_err(|e| format!("[IO_ERROR] 创建文件夹失败: {e}"))?;
    Ok(full.to_string_lossy().to_string())
}

pub fn rename_entry(old_path: &str, new_name: &str) -> Result<String, String> {
    let trimmed = validate_single_name(new_name)?;
    let src = Path::new(old_path);
    let parent = src
        .parent()
        .ok_or_else(|| "[INVALID_INPUT] 无效路径".to_string())?;
    let dst = parent.join(trimmed);
    if dst.exists() {
        return Err("[INVALID_INPUT] 目标名称已存在".into());
    }
    fs::rename(src, &dst).map_err(|e| format!("[IO_ERROR] 重命名失败: {e}"))?;
    Ok(dst.to_string_lossy().to_string())
}

/// Moves a file or folder to the OS Recycle Bin / Trash instead of irreversible physical deletion.
pub fn delete_entry(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Ok(());
    }
    trash::delete(target).map_err(|e| format!("[IO_ERROR] 移入系统回收站失败: {e}"))
}

pub fn save_image_asset(
    doc_path: Option<&str>,
    base64_data: &str,
    ext: &str,
) -> Result<String, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_data)
        .map_err(|e| format!("[INVALID_INPUT] 图片解码失败: {e}"))?;

    // Restrict pasted images to safe raster formats (disallow raw SVG script payloads).
    let safe_ext = match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" => ext.to_ascii_lowercase(),
        _ => "png".to_string(),
    };

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let file_name = format!("image-{pid}-{nanos}.{safe_ext}");

    if let Some(doc) = doc_path
        && let Some(parent) = Path::new(doc).parent()
    {
        let canon_parent = crate::security::resolve_canonical(parent)?;
        let assets_dir = canon_parent.join("assets");
        fs::create_dir_all(&assets_dir)
            .map_err(|e| format!("[SAVE_FAILED] 创建 assets 目录失败: {e}"))?;
        let canon_assets = crate::security::resolve_canonical(&assets_dir)?;
        if !canon_assets.starts_with(&canon_parent) {
            return Err("[UNAUTHORIZED] 拒绝向文档目录外的符号链接 assets 写入图片".into());
        }
        let out = canon_assets.join(&file_name);
        fs::write(&out, &bytes).map_err(|e| format!("[SAVE_FAILED] 保存图片失败: {e}"))?;
        return Ok(format!("assets/{file_name}"));
    }

    let fallback_dir = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("kerno")
        .join("assets");
    fs::create_dir_all(&fallback_dir)
        .map_err(|e| format!("[SAVE_FAILED] 创建缓存目录失败: {e}"))?;
    let out = fallback_dir.join(&file_name);
    fs::write(&out, &bytes).map_err(|e| format!("[SAVE_FAILED] 保存图片失败: {e}"))?;
    Ok(out.to_string_lossy().replace('\\', "/"))
}

pub fn platform_info() -> PlatformInfo {
    PlatformInfo {
        os: std::env::consts::OS.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kerno-test-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_path_traversal_names() {
        let dir = temp_test_dir("traversal");
        let dir_s = dir.to_string_lossy().to_string();
        assert!(create_new_file(&dir_s, "../escape.md").is_err());
        assert!(create_new_file(&dir_s, "sub\\bad.md").is_err());
        assert!(create_new_folder(&dir_s, "..").is_err());
        let ok_file = create_new_file(&dir_s, "safe").unwrap();
        assert!(ok_file.ends_with("safe.md"));
        assert!(rename_entry(&ok_file, "../evil.md").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_workspace_and_ignores_hidden_and_node_modules() {
        let dir = temp_test_dir("tree");
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        fs::write(dir.join("node_modules").join("skip.md"), "# skip").unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join(".git").join("skip.md"), "# skip").unwrap();
        fs::write(dir.join("notes.md"), "# Notes").unwrap();
        fs::write(dir.join("image.png"), b"png").unwrap();

        let tree = list_workspace_tree(&dir, 4).unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].name, "notes.md");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_tree_enforces_depth_symlinks_cycles_permissions_and_entry_cap() {
        let ws = temp_test_dir("tree-sec");
        let outside = temp_test_dir("tree-outside");
        fs::write(outside.join("secret.md"), "secret").unwrap();

        // Deep nested dirs (depth 0..5)
        let deep = ws.join("a").join("b").join("c").join("d");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("too_deep.md"), "deep").unwrap();
        fs::write(ws.join("a").join("ok.md"), "ok").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            // File symlink & external dir symlink & symlink loop
            let _ = symlink(outside.join("secret.md"), ws.join("link_file.md"));
            let _ = symlink(&outside, ws.join("link_outside_dir"));
            let _ = symlink(&ws, ws.join("a").join("loop_back"));

            // Unreadable directory
            let locked = ws.join("locked_dir");
            fs::create_dir_all(&locked).unwrap();
            fs::write(locked.join("hidden.md"), "x").unwrap();
            let _ = fs::set_permissions(&locked, fs::Permissions::from_mode(0o000));
        }

        let report = list_workspace_tree_with_limits(&ws, 2, 500, Duration::from_secs(2)).unwrap();
        // Verify symlinks and external dirs are excluded
        let names: Vec<String> = report.nodes.iter().map(|n| n.name.clone()).collect();
        assert!(!names.contains(&"link_file.md".to_string()));
        assert!(!names.contains(&"link_outside_dir".to_string()));

        // Verify depth limit respected (a/b/c/d/too_deep.md at depth 4 must not appear when max_depth=2)
        fn contains_name(nodes: &[FileNode], target: &str) -> bool {
            nodes
                .iter()
                .any(|n| n.name == target || contains_name(&n.children, target))
        }
        assert!(contains_name(&report.nodes, "ok.md"));
        assert!(!contains_name(&report.nodes, "too_deep.md"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Permission error on locked_dir must be reported, not silently swallowed
            assert!(
                !report.skipped_errors.is_empty(),
                "expected permission error to be reported in skipped_errors"
            );
            let _ = fs::set_permissions(ws.join("locked_dir"), fs::Permissions::from_mode(0o755));
        }

        // Large directory entry cap test
        let large = temp_test_dir("tree-large");
        for i in 0..40 {
            fs::write(large.join(format!("doc-{i:02}.md")), "# hi").unwrap();
        }
        let capped =
            list_workspace_tree_with_limits(&large, 4, 15, Duration::from_secs(2)).unwrap();
        assert!(capped.truncated);
        assert!(capped.nodes.len() <= 15);

        let _ = fs::remove_dir_all(&ws);
        let _ = fs::remove_dir_all(&outside);
        let _ = fs::remove_dir_all(&large);
    }

    #[cfg(unix)]
    #[test]
    fn read_text_file_rejects_symlink_via_o_nofollow() {
        let dir = temp_test_dir("nofollow");
        let real = dir.join("real.md");
        let link = dir.join("link.md");
        fs::write(&real, "hello").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        assert_eq!(read_text_file(&real.to_string_lossy()).unwrap(), "hello");
        assert!(read_text_file(&link.to_string_lossy()).is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_replaces_cleanly_preserves_perms_and_handles_concurrency() {
        let dir = temp_test_dir("atomic");
        let target = dir.join("doc.md");
        write_text_file(&target.to_string_lossy(), "v1 content").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "v1 content");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        }

        write_text_file(&target.to_string_lossy(), "v2 updated content").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "v2 updated content");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "Unix file permissions must be preserved");
        }

        // Concurrent multi-threaded saves to the same target must all succeed without corrupting content
        let target_str = target.to_string_lossy().to_string();
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let p = target_str.clone();
                std::thread::spawn(move || {
                    let body = format!("writer-{i}: {}", "x".repeat(4096));
                    write_text_file(&p, &body).unwrap();
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let final_content = fs::read_to_string(&target).unwrap();
        assert!(final_content.starts_with("writer-"));
        assert_eq!(final_content.len(), "writer-0: ".len() + 4096);

        // Ensure no leftover .kerno-tmp-* files
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(".kerno-tmp-"))
            .collect();
        assert!(leftovers.is_empty());

        // Attempting to write onto a directory path must fail cleanly without leaving temp files
        let subdir = dir.join("as_dir");
        fs::create_dir_all(&subdir).unwrap();
        assert!(write_text_file(&subdir.to_string_lossy(), "fail").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_utf8_bom_utf16_and_gb18030_text_files_and_rejects_binary() {
        let dir = temp_test_dir("encodings");

        // 1. UTF-8 with BOM
        let utf8_bom = dir.join("utf8_bom.txt");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("你好 Kerno".as_bytes());
        fs::write(&utf8_bom, bytes).unwrap();
        assert_eq!(read_text_file(&utf8_bom.to_string_lossy()).unwrap(), "你好 Kerno");

        // 2. GB18030 / GBK Chinese .txt
        let gbk_file = dir.join("gbk.txt");
        let (encoded, _, had_err) = encoding_rs::GB18030.encode("中文 GBK 文本测试\r\n第二行");
        assert!(!had_err);
        fs::write(&gbk_file, encoded.as_ref()).unwrap();
        assert_eq!(
            read_text_file(&gbk_file.to_string_lossy()).unwrap(),
            "中文 GBK 文本测试\r\n第二行"
        );

        // 3. UTF-16 LE with BOM
        let utf16_file = dir.join("utf16le.txt");
        let mut u16_bytes = vec![0xFF, 0xFE];
        for unit in "UTF16 中文测试".encode_utf16() {
            u16_bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(&utf16_file, u16_bytes).unwrap();
        assert_eq!(
            read_text_file(&utf16_file.to_string_lossy()).unwrap(),
            "UTF16 中文测试"
        );

        // 4. Binary file with NUL bytes must be rejected
        let bin_file = dir.join("binary.txt");
        fs::write(&bin_file, [0x89, 0x50, 0x4E, 0x47, 0x00, 0x01, 0x02]).unwrap();
        let err = read_text_file(&bin_file.to_string_lossy()).unwrap_err();
        assert!(err.starts_with("[CORRUPT_DATA]"));

        let _ = fs::remove_dir_all(&dir);
    }
}
