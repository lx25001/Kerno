use kerno_sync_server::auth::AuthManager;
use kerno_sync_server::server::{SyncServerState, serve};
use kerno_sync_server::storage::VaultStorage;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() {
    let bind = std::env::var("KERNO_SYNC_BIND").unwrap_or_else(|_| "127.0.0.1:8787".to_string());
    let data_dir = PathBuf::from(
        std::env::var("KERNO_SYNC_DATA_DIR").unwrap_or_else(|_| "./kerno-sync-data".to_string()),
    );
    let token = match std::env::var("KERNO_SYNC_TOKEN") {
        Ok(t) if t.trim().len() >= 12 => t,
        _ => {
            eprintln!("Error: KERNO_SYNC_TOKEN must be set (min 12 chars). Refusing to start.");
            std::process::exit(1);
        }
    };

    let auth = AuthManager::new(token, &data_dir).expect("failed to initialize AuthManager");
    let storage = VaultStorage::open(&data_dir).expect("failed to open VaultStorage");
    let state = Arc::new(SyncServerState { auth, storage });

    let listener = TcpListener::bind(&bind)
        .await
        .expect("failed to bind Kerno Sync server address");
    println!(
        "Kerno Sync Server v{} listening on http://{bind} (data: {})",
        env!("CARGO_PKG_VERSION"),
        data_dir.display()
    );

    if let Err(e) = serve(listener, state).await {
        eprintln!("Kerno Sync Server exited with error: {e}");
        std::process::exit(1);
    }
}
