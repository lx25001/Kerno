use crate::knowledge::{DocLinks, KnowledgeIndex};
use crate::security::AuthorizedPaths;
use crate::services::watcher::WorkspaceWatcher;
use crate::workspace::{FileNode, SearchMatch, list_workspace_tree};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn watch_directory(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
    watcher_state: State<'_, WorkspaceWatcher>,
    root: String,
) -> Result<(), String> {
    let canon = auth.verify_workspace_dir(&root)?;
    watcher_state.watch(app, &canon)
}

#[tauri::command]
pub fn list_workspace(
    auth: State<'_, AuthorizedPaths>,
    root: String,
) -> Result<Vec<FileNode>, String> {
    let canon = auth.verify_workspace_dir(&root)?;
    list_workspace_tree(&canon, 6)
}

#[tauri::command]
pub async fn search_in_workspace(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    root: String,
    query: String,
) -> Result<Vec<SearchMatch>, String> {
    let canon = auth
        .verify_workspace_dir(&root)?
        .to_string_lossy()
        .to_string();
    let index = kb.inner().clone();
    tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || index.search(&canon, &query, 150)),
    )
    .await
    .map_err(|_| "[TIMEOUT] 全文搜索超时".to_string())?
    .map_err(|e| format!("[IO_ERROR] 搜索任务异常: {e}"))?
}

#[tauri::command]
pub async fn analyze_links(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    root: String,
    active_path: Option<String>,
    active_content: String,
) -> Result<DocLinks, String> {
    let canon_root = if root.trim().is_empty() {
        String::new()
    } else {
        auth.verify_workspace_dir(&root)?
            .to_string_lossy()
            .to_string()
    };
    let verified_active = match active_path {
        Some(ref p) => Some(auth.verify_read(p)?.to_string_lossy().to_string()),
        None => None,
    };
    let index = kb.inner().clone();
    tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            index.analyze_links(&canon_root, verified_active.as_deref(), &active_content)
        }),
    )
    .await
    .map_err(|_| "[TIMEOUT] 双链扫描超时".to_string())?
    .map_err(|e| format!("[IO_ERROR] 双链分析异常: {e}"))
}
