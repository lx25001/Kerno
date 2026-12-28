use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct FileNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<FileNode>,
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
    build_tree(root, 0, max_depth)
}

fn build_tree(dir: &Path, depth: usize, max_depth: usize) -> Result<Vec<FileNode>, String> {
    if depth > max_depth {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(dir).map_err(|e| format!("无法读取目录 {}: {e}", dir.display()))?;
    let mut dirs_vec = Vec::new();
    let mut files_vec = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if should_skip_dir(&name) {
                continue;
            }
            let children = build_tree(&path, depth + 1, max_depth).unwrap_or_default();
            dirs_vec.push(FileNode {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir: true,
                children,
            });
        } else if is_supported_doc(&path) {
            files_vec.push(FileNode {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir: false,
                children: Vec::new(),
            });
        }
    }

    dirs_vec.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    files_vec.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs_vec.extend(files_vec);
    Ok(dirs_vec)
}

pub fn read_text_file(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("读取文件失败: {e}"))
}

pub fn write_text_file(path: &str, content: &str) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| format!("创建父目录失败: {e}"))?;
        }
    }
    fs::write(path, content).map_err(|e| format!("保存文件失败: {e}"))
}

fn validate_single_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("名称不能为空".into());
    }
    if trimmed == "." || trimmed == ".." || trimmed.contains('/') || trimmed.contains('\\') {
        return Err("名称不能包含路径分隔符或 ..".into());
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
        return Err("同名文件已存在".into());
    }
    fs::write(&full, "").map_err(|e| format!("创建文件失败: {e}"))?;
    Ok(full.to_string_lossy().to_string())
}

pub fn create_new_folder(dir: &str, folder_name: &str) -> Result<String, String> {
    let trimmed = validate_single_name(folder_name)?;
    let full: PathBuf = Path::new(dir).join(trimmed);
    if full.exists() {
        return Err("同名文件夹已存在".into());
    }
    fs::create_dir_all(&full).map_err(|e| format!("创建文件夹失败: {e}"))?;
    Ok(full.to_string_lossy().to_string())
}

pub fn rename_entry(old_path: &str, new_name: &str) -> Result<String, String> {
    let trimmed = validate_single_name(new_name)?;
    let src = Path::new(old_path);
    let parent = src.parent().ok_or_else(|| "无效路径".to_string())?;
    let dst = parent.join(trimmed);
    if dst.exists() {
        return Err("目标名称已存在".into());
    }
    fs::rename(src, &dst).map_err(|e| format!("重命名失败: {e}"))?;
    Ok(dst.to_string_lossy().to_string())
}

pub fn delete_entry(path: &str) -> Result<(), String> {
    let target = Path::new(path);
    if !target.exists() {
        return Ok(());
    }
    if target.is_dir() {
        fs::remove_dir_all(target).map_err(|e| format!("删除目录失败: {e}"))
    } else {
        fs::remove_file(target).map_err(|e| format!("删除文件失败: {e}"))
    }
}

pub fn save_image_asset(doc_path: Option<&str>, base64_data: &str, ext: &str) -> Result<String, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64_data)
        .map_err(|e| format!("图片解码失败: {e}"))?;

    let safe_ext = match ext.to_ascii_lowercase().as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => ext.to_ascii_lowercase(),
        _ => "png".to_string(),
    };

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let file_name = format!("image-{ts}.{safe_ext}");

    if let Some(doc) = doc_path {
        if let Some(parent) = Path::new(doc).parent() {
            let assets_dir = parent.join("assets");
            fs::create_dir_all(&assets_dir).map_err(|e| format!("创建 assets 目录失败: {e}"))?;
            let out = assets_dir.join(&file_name);
            fs::write(&out, &bytes).map_err(|e| format!("保存图片失败: {e}"))?;
            return Ok(format!("assets/{file_name}"));
        }
    }

    let fallback_dir = dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("kerno")
        .join("assets");
    fs::create_dir_all(&fallback_dir).map_err(|e| format!("创建缓存目录失败: {e}"))?;
    let out = fallback_dir.join(&file_name);
    fs::write(&out, &bytes).map_err(|e| format!("保存图片失败: {e}"))?;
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
}
