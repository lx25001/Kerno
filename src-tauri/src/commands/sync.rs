use crate::security::AuthorizedPaths;
use crate::sync::{
    SyncDeviceInfo, SyncPublicConfig, SyncReport, get_sync_status, list_sync_devices,
    revoke_sync_device, save_sync_config, sync_configured_workspace, test_sync_connection,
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
    e2ee_passphrase: Option<String>,
) -> Result<SyncPublicConfig, String> {
    save_sync_config(enabled, server_url, token, device_name, e2ee_passphrase)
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
    tokio::time::timeout(Duration::from_secs(60), sync_configured_workspace(&canon))
        .await
        .map_err(|_| "[TIMEOUT] Kerno Sync 同步超时".to_string())?
}

#[tauri::command]
pub async fn sync_list_devices() -> Result<Vec<SyncDeviceInfo>, String> {
    tokio::time::timeout(Duration::from_secs(15), list_sync_devices())
        .await
        .map_err(|_| "[TIMEOUT] 获取同步设备列表超时".to_string())?
}

#[tauri::command]
pub async fn sync_revoke_device(device_id: String) -> Result<(), String> {
    tokio::time::timeout(Duration::from_secs(15), revoke_sync_device(&device_id))
        .await
        .map_err(|_| "[TIMEOUT] 撤销同步设备超时".to_string())?
}

#[tauri::command]
pub async fn sync_test_connection(
    server_url: String,
    token: Option<String>,
) -> Result<String, String> {
    tokio::time::timeout(
        Duration::from_secs(12),
        test_sync_connection(&server_url, token.as_deref()),
    )
    .await
    .map_err(|_| "[TIMEOUT] 测试连接超时".to_string())?
}
