use crate::security::AuthorizedPaths;
use crate::sync::{
    SyncPublicConfig, SyncReport, get_sync_status, save_sync_config, sync_configured_workspace,
};
use std::time::Duration;
use tauri::State;

#[tauri::command]
pub fn sync_get_status(auth: State<'_, AuthorizedPaths>) -> SyncPublicConfig {
    let root = auth.get_trusted_session().workspace_root;
    get_sync_status(root.as_deref())
}

#[tauri::command]
pub fn sync_configure(
    enabled: bool,
    server_url: String,
    token: Option<String>,
    device_name: String,
) -> Result<SyncPublicConfig, String> {
    save_sync_config(enabled, server_url, token, device_name)
}

#[tauri::command]
pub async fn sync_now(
    auth: State<'_, AuthorizedPaths>,
    root: String,
) -> Result<SyncReport, String> {
    let canon = auth
        .verify_workspace_dir(&root)?
        .to_string_lossy()
        .to_string();
    tokio::time::timeout(Duration::from_secs(30), sync_configured_workspace(&canon))
        .await
        .map_err(|_| "[TIMEOUT] Kerno Sync 同步超时".to_string())?
}
