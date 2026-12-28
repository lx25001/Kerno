use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct GitCommit {
    pub hash: String,
    pub short_hash: String,
    pub date: String,
    pub author: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GitStatusInfo {
    pub is_repo: bool,
    pub branch: String,
    pub dirty: bool,
    pub commits: Vec<GitCommit>,
}

const MAX_GIT_OUTPUT_BYTES: usize = 4 * 1024 * 1024; // 4 MiB output cap

/// Strictly validates a Git commit hash (4–40 ASCII hex characters) to prevent option injection.
pub fn validate_commit_hash(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.len() < 4 || trimmed.len() > 40 {
        return Err("[INVALID_INPUT] 无效的 Git 提交哈希长度".into());
    }
    if !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("[INVALID_INPUT] Git 提交哈希包含非法字符".into());
    }
    Ok(trimmed)
}

fn truncate_output(bytes: &[u8]) -> String {
    if bytes.len() <= MAX_GIT_OUTPUT_BYTES {
        String::from_utf8_lossy(bytes).to_string()
    } else {
        let mut s = String::from_utf8_lossy(&bytes[..MAX_GIT_OUTPUT_BYTES]).to_string();
        s.push_str("\n\n... [输出超过 4 MiB 上限，已安全截断] ...");
        s
    }
}

fn git_cmd(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub fn file_history(file_path: &str, limit: usize) -> GitStatusInfo {
    let path = Path::new(file_path);
    let Some(dir) = path.parent() else {
        return GitStatusInfo {
            is_repo: false,
            branch: String::new(),
            dirty: false,
            commits: Vec::new(),
        };
    };

    let inside = git_cmd(dir)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output();
    let Ok(out) = inside else {
        return GitStatusInfo {
            is_repo: false,
            branch: String::new(),
            dirty: false,
            commits: Vec::new(),
        };
    };
    if !out.status.success() || String::from_utf8_lossy(&out.stdout).trim() != "true" {
        return GitStatusInfo {
            is_repo: false,
            branch: String::new(),
            dirty: false,
            commits: Vec::new(),
        };
    }

    let branch = git_cmd(dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "HEAD".into());

    let dirty = git_cmd(dir)
        .args(["status", "--porcelain", "--", file_path])
        .output()
        .ok()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(false);

    let limit_arg = format!("-n{limit}");
    let log_out = git_cmd(dir)
        .args([
            "log",
            &limit_arg,
            "--pretty=format:%H%x1f%h%x1f%ad%x1f%an%x1f%s",
            "--date=short",
            "--",
            file_path,
        ])
        .output();

    let mut commits = Vec::new();
    if let Ok(o) = log_out
        && o.status.success()
    {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let parts: Vec<&str> = line.split('\x1f').collect();
            if parts.len() >= 5 {
                commits.push(GitCommit {
                    hash: parts[0].to_string(),
                    short_hash: parts[1].to_string(),
                    date: parts[2].to_string(),
                    author: parts[3].to_string(),
                    message: parts[4].to_string(),
                });
            }
        }
    }

    GitStatusInfo {
        is_repo: true,
        branch,
        dirty,
        commits,
    }
}

pub fn file_diff(file_path: &str, commit_hash: Option<&str>) -> Result<String, String> {
    let path = Path::new(file_path);
    let dir = path
        .parent()
        .ok_or_else(|| "[INVALID_INPUT] 无效文件路径".to_string())?;

    let output = if let Some(hash) = commit_hash {
        let safe_hash = validate_commit_hash(hash)?;
        git_cmd(dir)
            .args([
                "show",
                "--no-color",
                "--format=",
                safe_hash,
                "--",
                file_path,
            ])
            .output()
    } else {
        git_cmd(dir)
            .args(["diff", "--no-color", "--", file_path])
            .output()
    }
    .map_err(|e| format!("[GIT_FAILED] 无法执行 git: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "[GIT_FAILED] {}",
            truncate_output(&output.stderr).trim()
        ));
    }

    let text = truncate_output(&output.stdout);
    if text.trim().is_empty() {
        Ok("暂无差异".to_string())
    } else {
        Ok(text)
    }
}

pub fn quick_snapshot(file_path: &str, message: &str) -> Result<String, String> {
    let path = Path::new(file_path);
    let dir = path
        .parent()
        .ok_or_else(|| "[INVALID_INPUT] 无效文件路径".to_string())?;
    if message.chars().any(|c| c == '\0') {
        return Err("[INVALID_INPUT] 提交说明包含非法空字符".into());
    }
    let commit_msg = if message.trim().is_empty() {
        let fname = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".into());
        format!("docs: snapshot {fname}")
    } else {
        message.trim().chars().take(500).collect()
    };

    let add = git_cmd(dir)
        .args(["add", "--", file_path])
        .output()
        .map_err(|e| format!("[GIT_FAILED] git add 失败: {e}"))?;
    if !add.status.success() {
        return Err(format!(
            "[GIT_FAILED] {}",
            truncate_output(&add.stderr).trim()
        ));
    }

    let commit = git_cmd(dir)
        .args(["commit", "-m", &commit_msg, "--", file_path])
        .output()
        .map_err(|e| format!("[GIT_FAILED] git commit 失败: {e}"))?;
    if !commit.status.success() {
        let stderr = truncate_output(&commit.stderr).trim().to_string();
        let stdout = truncate_output(&commit.stdout).trim().to_string();
        return Err(format!(
            "[GIT_FAILED] {}",
            if !stderr.is_empty() { stderr } else { stdout }
        ));
    }

    Ok("快照已提交".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn temp_git_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kerno-git-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_git_option_injection_in_commit_hash() {
        assert!(validate_commit_hash("a1b2c3d").is_ok());
        assert!(validate_commit_hash("0123456789abcdef0123456789abcdef01234567").is_ok());
        // Option injection attempts must be rejected
        assert!(validate_commit_hash("--output=/tmp/pwn").is_err());
        assert!(validate_commit_hash("--ext-diff").is_err());
        assert!(validate_commit_hash("-p").is_err());
        assert!(validate_commit_hash("HEAD; rm -rf /").is_err());
        assert!(validate_commit_hash("abc").is_err()); // too short
        assert!(validate_commit_hash("").is_err());
    }

    #[test]
    fn handles_special_character_filenames_safely_in_git_snapshot() {
        let dir = temp_git_dir("special");
        let init = git_cmd(&dir).args(["init"]).output();
        if init.is_err() {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
        let _ = git_cmd(&dir)
            .args(["config", "user.email", "test@kerno.local"])
            .output();
        let _ = git_cmd(&dir)
            .args(["config", "user.name", "Kerno Test"])
            .output();

        let special_file = dir.join("note with spaces & $var (1).md");
        fs::write(&special_file, "# Initial\n").unwrap();
        let path_str = special_file.to_string_lossy().to_string();

        let snap = quick_snapshot(&path_str, "docs: test special & \"quoted\" msg");
        assert!(snap.is_ok(), "snapshot failed: {snap:?}");

        let info = file_history(&path_str, 10);
        assert!(info.is_repo);
        assert_eq!(info.commits.len(), 1);
        assert!(file_diff(&path_str, Some("--output=/tmp/evil")).is_err());
        assert!(file_diff(&path_str, Some(&info.commits[0].hash)).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }
}
