mod commands;
mod drafts;
mod error;
mod export;
mod git;
mod knowledge;
mod markdown;
mod security;
mod services;
mod sync;
mod sync_crypto;
mod workspace;

use commands::document::{
    analyze_markdown, clear_drafts, close_document, create_document, create_folder,
    delete_document, get_document_mtime, load_drafts, load_drafts_report, read_document,
    rename_document, render_markdown_html, save_drafts, save_pasted_image, write_document,
};
use commands::export::{export_html_file, export_typst_file};
use commands::git::{git_file_diff, git_file_history, git_quick_snapshot};
use commands::sync::{
    sync_configure, sync_get_status, sync_list_devices, sync_now, sync_revoke_device,
    sync_test_connection,
};
use commands::system::{
    PendingFiles, authorize_and_emit_files, detect_os_theme, extract_file_args, get_platform_info,
    get_system_theme, get_trusted_session, grant_asset_dir, is_default_markdown_app,
    open_default_apps_settings, open_external_url, pick_and_authorize_file,
    pick_and_authorize_folder, pick_and_authorize_save_path, set_window_theme, take_pending_files,
};
use commands::workspace::{analyze_links, list_workspace, search_in_workspace, watch_directory};
use knowledge::KnowledgeIndex;
use security::AuthorizedPaths;
use services::watcher::WorkspaceWatcher;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{DragDropEvent, Emitter, Manager, WindowEvent};
use workspace::is_supported_doc;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let startup_files = extract_file_args(std::env::args());
    let session_file = dirs::data_local_dir().map(|d| d.join("kerno").join("session.json"));
    let auth_guard = AuthorizedPaths::new(session_file);

    let mut initial_authorized = Vec::new();
    for f in startup_files {
        if let Ok(canon) = auth_guard.authorize_file(Path::new(&f)) {
            initial_authorized.push(canon.to_string_lossy().to_string());
        }
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let files = extract_file_args(args);
            authorize_and_emit_files(app, files);
        }))
        .manage(auth_guard)
        .manage(PendingFiles(Mutex::new(initial_authorized)))
        .manage(WorkspaceWatcher::new())
        .manage(Arc::new(KnowledgeIndex::new()))
        .setup(|app| {
            if let Some(pending) = app.try_state::<PendingFiles>()
                && let Ok(guard) = pending.0.lock()
            {
                for f in guard.iter() {
                    if let Some(parent) = Path::new(f).parent() {
                        grant_asset_dir(app.handle(), parent);
                    }
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                {
                    let _ = window.set_decorations(false);
                }
                let app_handle = app.handle().clone();
                let win_clone = window.clone();
                window.on_window_event(move |event| match event {
                    WindowEvent::ThemeChanged(_) => {
                        let os_theme = detect_os_theme(&win_clone);
                        let _ = app_handle.emit("kerno://system-theme-changed", os_theme);
                    }
                    WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                        let doc_paths: Vec<String> = paths
                            .iter()
                            .filter(|p| p.is_file() && is_supported_doc(p))
                            .map(|p| p.to_string_lossy().to_string())
                            .collect();
                        authorize_and_emit_files(&app_handle, doc_paths);
                    }
                    _ => {}
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_platform_info,
            get_trusted_session,
            get_system_theme,
            set_window_theme,
            is_default_markdown_app,
            open_default_apps_settings,
            open_external_url,
            pick_and_authorize_file,
            pick_and_authorize_folder,
            pick_and_authorize_save_path,
            watch_directory,
            save_drafts,
            load_drafts,
            load_drafts_report,
            clear_drafts,
            take_pending_files,
            read_document,
            get_document_mtime,
            write_document,
            list_workspace,
            create_document,
            create_folder,
            rename_document,
            delete_document,
            close_document,
            save_pasted_image,
            search_in_workspace,
            analyze_links,
            git_file_history,
            git_file_diff,
            git_quick_snapshot,
            analyze_markdown,
            render_markdown_html,
            export_html_file,
            export_typst_file,
            sync_get_status,
            sync_configure,
            sync_now,
            sync_list_devices,
            sync_revoke_device,
            sync_test_connection,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Kerno application");

    app.run(|_app_handle, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = _event {
            let files: Vec<String> = urls
                .into_iter()
                .filter_map(|url| url.to_file_path().ok())
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            authorize_and_emit_files(_app_handle, files);
        }
    });
}
