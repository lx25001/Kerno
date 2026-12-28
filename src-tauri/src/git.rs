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
    if let Ok(o) = log_out {
        if o.status.success() {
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
    let dir = path.parent().ok_or_else(|| "无效文件路径".to_string())?;

    let output = if let Some(hash) = commit_hash {
        git_cmd(dir)
            .args(["show", "--no-color", "--format=", hash, "--", file_path])
            .output()
    } else {
        git_cmd(dir)
            .args(["diff", "--no-color", "--", file_path])
            .output()
    }
    .map_err(|e| format!("无法执行 git: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    let text = String::from_utf8_lossy(&output.stdout).to_string();
    if text.trim().is_empty() {
        Ok("暂无差异".to_string())
    } else {
        Ok(text)
    }
}

pub fn quick_snapshot(file_path: &str, message: &str) -> Result<String, String> {
    let path = Path::new(file_path);
    let dir = path.parent().ok_or_else(|| "无效文件路径".to_string())?;
    let commit_msg = if message.trim().is_empty() {
        let fname = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".into());
        format!("docs: snapshot {fname}")
    } else {
        message.trim().to_string()
    };

    let add = git_cmd(dir)
        .args(["add", "--", file_path])
        .output()
        .map_err(|e| format!("git add 失败: {e}"))?;
    if !add.status.success() {
        return Err(String::from_utf8_lossy(&add.stderr).trim().to_string());
    }

    let commit = git_cmd(dir)
        .args(["commit", "-m", &commit_msg, "--", file_path])
        .output()
        .map_err(|e| format!("git commit 失败: {e}"))?;
    if !commit.status.success() {
        let stderr = String::from_utf8_lossy(&commit.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&commit.stdout).trim().to_string();
        return Err(if !stderr.is_empty() { stderr } else { stdout });
    }

    Ok("快照已提交".to_string())
}
