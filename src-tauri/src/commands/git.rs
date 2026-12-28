use crate::git::{GitStatusInfo, file_diff, file_history, quick_snapshot};
use crate::security::AuthorizedPaths;
use std::time::Duration;
use tauri::State;

#[tauri::command]
pub async fn git_file_history(
    auth: State<'_, AuthorizedPaths>,
    path: String,
) -> Result<GitStatusInfo, String> {
    let canon = auth.verify_read(&path)?.to_string_lossy().to_string();
    tokio::time::timeout(
        Duration::from_secs(12),
        tokio::task::spawn_blocking(move || file_history(&canon, 25)),
    )
    .await
    .map_err(|_| "[TIMEOUT] Git 历史查询超时".to_string())?
    .map_err(|e| format!("[GIT_FAILED] Git 任务异常: {e}"))
}

#[tauri::command]
pub async fn git_file_diff(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    commit_hash: Option<String>,
) -> Result<String, String> {
    let canon = auth.verify_read(&path)?.to_string_lossy().to_string();
    tokio::time::timeout(
        Duration::from_secs(12),
        tokio::task::spawn_blocking(move || file_diff(&canon, commit_hash.as_deref())),
    )
    .await
    .map_err(|_| "[TIMEOUT] Git Diff 查询超时".to_string())?
    .map_err(|e| format!("[GIT_FAILED] Git 任务异常: {e}"))?
}

#[tauri::command]
pub async fn git_quick_snapshot(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    message: String,
) -> Result<String, String> {
    let canon = auth.verify_write(&path)?.to_string_lossy().to_string();
    tokio::time::timeout(
        Duration::from_secs(15),
        tokio::task::spawn_blocking(move || quick_snapshot(&canon, &message)),
    )
    .await
    .map_err(|_| "[TIMEOUT] Git 快照提交超时（请检查是否存在交互式 Git Hook）".to_string())?
    .map_err(|e| format!("[GIT_FAILED] Git 任务异常: {e}"))?
}
