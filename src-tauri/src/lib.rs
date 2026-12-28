mod drafts;
mod export;
mod git;
mod knowledge;
mod markdown;
mod security;
mod workspace;

use drafts::{DraftEntry, clear_drafts_at, default_drafts_path, load_drafts_from, save_drafts_to};
use export::export_typst_or_pdf;
use git::{GitStatusInfo, file_diff, file_history, quick_snapshot};
use knowledge::{
    DocLinks, analyze_workspace_links, ranked_search_workspace, update_wikilinks_on_rename,
};
use markdown::{AnalysisResult, analyze_document, export_standalone_html, render_html_fragment};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use security::{AuthorizedPaths, TrustedSession, open_url_safely};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, Theme, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use workspace::{
    FileNode, PlatformInfo, SearchMatch, create_new_file, create_new_folder, delete_entry,
    is_supported_doc, list_workspace_tree, platform_info, read_text_file, rename_entry,
    save_image_asset, write_text_file,
};

struct PendingFiles(Mutex<Vec<String>>);
struct WorkspaceWatcher(Mutex<Option<RecommendedWatcher>>);

fn grant_asset_dir(app: &AppHandle, dir: &Path) {
    if dir.is_dir() {
        let _ = app.asset_protocol_scope().allow_directory(dir, true);
    }
}

fn extract_file_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .skip(1)
        .map(|s| s.as_ref().to_string())
        .filter(|arg| !arg.starts_with('-') && Path::new(arg).is_file())
        .collect()
}

fn authorize_and_emit_files(app: &AppHandle, files: Vec<String>) {
    if files.is_empty() {
        return;
    }
    let mut authorized = Vec::new();
    if let Some(auth) = app.try_state::<AuthorizedPaths>() {
        for f in files {
            if let Ok(canon) = auth.authorize_file(Path::new(&f)) {
                if let Some(parent) = canon.parent() {
                    grant_asset_dir(app, parent);
                }
                authorized.push(canon.to_string_lossy().to_string());
            }
        }
    }
    if authorized.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<PendingFiles>()
        && let Ok(mut guard) = state.0.lock()
    {
        for f in &authorized {
            if !guard.contains(f) {
                guard.push(f.clone());
            }
        }
    }
    let _ = app.emit("kerno://open-files", authorized);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Reads the true OS application theme directly so WebView overrides never stale it.
#[cfg(target_os = "windows")]
fn detect_os_theme(window: &WebviewWindow) -> String {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) =
        hkcu.open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        && let Ok(val) = key.get_value::<u32, _>("AppsUseLightTheme")
    {
        return if val == 0 {
            "dark".to_string()
        } else {
            "light".to_string()
        };
    }
    match window.theme() {
        Ok(Theme::Dark) => "dark".to_string(),
        _ => "light".to_string(),
    }
}

#[cfg(not(target_os = "windows"))]
fn detect_os_theme(window: &WebviewWindow) -> String {
    match window.theme() {
        Ok(Theme::Dark) => "dark".to_string(),
        _ => "light".to_string(),
    }
}

#[tauri::command]
fn get_platform_info() -> PlatformInfo {
    platform_info()
}

#[tauri::command]
fn get_trusted_session(app: AppHandle, auth: State<'_, AuthorizedPaths>) -> TrustedSession {
    let session = auth.get_trusted_session();
    if let Some(ref root) = session.workspace_root {
        grant_asset_dir(&app, Path::new(root));
    }
    for f in &session.open_files {
        if let Some(parent) = Path::new(f).parent() {
            grant_asset_dir(&app, parent);
        }
    }
    session
}

#[tauri::command]
fn get_system_theme(window: WebviewWindow) -> String {
    detect_os_theme(&window)
}

#[tauri::command]
fn set_window_theme(window: WebviewWindow, mode: String) -> Result<String, String> {
    let target = match mode.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    };
    window
        .set_theme(target)
        .map_err(|e| format!("设置窗口主题失败: {e}"))?;
    Ok(detect_os_theme(&window))
}

#[tauri::command]
fn is_default_markdown_app() -> bool {
    #[cfg(target_os = "windows")]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(uc) = hkcu.open_subkey(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.md\\UserChoice",
        ) && let Ok(prog_id) = uc.get_value::<String, _>("ProgId")
        {
            return prog_id.to_ascii_lowercase().contains("kerno");
        }
        if let Ok(md_key) = hkcu.open_subkey("Software\\Classes\\.md")
            && let Ok(val) = md_key.get_value::<String, _>("")
        {
            return val.to_ascii_lowercase().contains("kerno");
        }
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

#[tauri::command]
fn open_default_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        if let Ok(exe) = std::env::current_exe() {
            let exe_str = exe.to_string_lossy().to_string();
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            if let Ok((prog, _)) = hkcu.create_subkey("Software\\Classes\\Kerno.Markdown") {
                let _ = prog.set_value("", &"Markdown 文档 (Kerno)");
                if let Ok((icon, _)) = prog.create_subkey("DefaultIcon") {
                    let _ = icon.set_value("", &format!("{exe_str},0"));
                }
                if let Ok((cmd, _)) = prog.create_subkey("shell\\open\\command") {
                    let _ = cmd.set_value("", &format!("\"{exe_str}\" \"%1\""));
                }
            }
            for ext in [".md", ".markdown"] {
                if let Ok((ow, _)) =
                    hkcu.create_subkey(format!("Software\\Classes\\{ext}\\OpenWithProgids"))
                {
                    let _ = ow.set_value("Kerno.Markdown", &"");
                }
            }
        }

        let op: Vec<u16> = OsStr::new("open")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let target: Vec<u16> = OsStr::new("ms-settings:defaultapps")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Null-terminated UTF-16 strings live for the duration of ShellExecuteW.
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if rc <= 32 {
            return Err(format!("无法打开默认应用设置 (code: {rc})"));
        }
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    open_url_safely(&url)
}

#[tauri::command]
async fn pick_and_authorize_file(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
) -> Result<Option<String>, String> {
    let app_clone = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter("Markdown", &["md", "markdown", "mdown", "mkd", "txt"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| format!("打开文件对话框失败: {e}"))?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let pb: PathBuf = file_path
        .into_path()
        .map_err(|e| format!("无法解析所选文件路径: {e}"))?;
    let canon = auth.authorize_file(&pb)?;
    if let Some(parent) = canon.parent() {
        grant_asset_dir(&app, parent);
    }
    Ok(Some(canon.to_string_lossy().to_string()))
}

#[tauri::command]
async fn pick_and_authorize_folder(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
) -> Result<Option<String>, String> {
    let app_clone = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_clone.dialog().file().blocking_pick_folder()
    })
    .await
    .map_err(|e| format!("打开目录对话框失败: {e}"))?;

    let Some(dir_path) = picked else {
        return Ok(None);
    };
    let pb: PathBuf = dir_path
        .into_path()
        .map_err(|e| format!("无法解析所选目录路径: {e}"))?;
    let canon = auth.authorize_workspace(&pb)?;
    grant_asset_dir(&app, &canon);
    Ok(Some(canon.to_string_lossy().to_string()))
}

#[tauri::command]
async fn pick_and_authorize_save_path(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
    default_name: String,
    ext: String,
) -> Result<Option<String>, String> {
    let app_clone = app.clone();
    let ext_clone = ext.clone();
    let picked = tokio::task::spawn_blocking(move || {
        let mut dialog = app_clone.dialog().file().set_file_name(&default_name);
        dialog = match ext_clone.as_str() {
            "html" => dialog.add_filter("HTML Document", &["html"]),
            "typ" => dialog.add_filter("Typst Source", &["typ"]),
            "pdf" => dialog.add_filter("PDF Document (Typst)", &["pdf"]),
            _ => dialog.add_filter("Markdown Document", &["md", "markdown", "txt"]),
        };
        dialog.blocking_save_file()
    })
    .await
    .map_err(|e| format!("打开保存对话框失败: {e}"))?;

    let Some(save_path) = picked else {
        return Ok(None);
    };
    let pb: PathBuf = save_path
        .into_path()
        .map_err(|e| format!("无法解析保存路径: {e}"))?;

    let canon = if matches!(ext.as_str(), "html" | "typ" | "pdf") {
        auth.authorize_export_target(&pb)?
    } else {
        let c = auth.authorize_file(&pb)?;
        if let Some(parent) = c.parent() {
            grant_asset_dir(&app, parent);
        }
        c
    };
    Ok(Some(canon.to_string_lossy().to_string()))
}

#[tauri::command]
fn watch_directory(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
    watcher_state: State<'_, WorkspaceWatcher>,
    root: String,
) -> Result<(), String> {
    let canon = auth.verify_workspace_dir(&root)?;
    let app_handle = app.clone();
    let pending_batch: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let flush_scheduled: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));

    let batch_cb = pending_batch.clone();
    let sched_cb = flush_scheduled.clone();

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_) => {
                    let paths: Vec<String> = event
                        .paths
                        .into_iter()
                        .filter(|p| is_supported_doc(p))
                        .map(|p| {
                            security::resolve_canonical(&p)
                                .unwrap_or_else(|_| security::normalize_display_path(&p))
                                .to_string_lossy()
                                .to_string()
                        })
                        .collect();
                    if paths.is_empty() {
                        return;
                    }
                    if let Ok(mut set) = batch_cb.lock() {
                        for p in paths {
                            set.insert(p);
                        }
                    }
                    let should_spawn = if let Ok(mut flag) = sched_cb.lock() {
                        if !*flag {
                            *flag = true;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if should_spawn {
                        let batch_emit = batch_cb.clone();
                        let sched_emit = sched_cb.clone();
                        let app_emit = app_handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(350));
                            let collected: Vec<String> = batch_emit
                                .lock()
                                .map(|mut s| s.drain().collect())
                                .unwrap_or_default();
                            if let Ok(mut flag) = sched_emit.lock() {
                                *flag = false;
                            }
                            if !collected.is_empty() {
                                let _ = app_emit.emit("kerno://file-changed", collected);
                            }
                        });
                    }
                }
                _ => {}
            }
        }
    })
    .map_err(|e| format!("初始化目录监听失败: {e}"))?;

    watcher
        .watch(&canon, RecursiveMode::Recursive)
        .map_err(|e| format!("监听目录失败: {e}"))?;

    if let Ok(mut guard) = watcher_state.0.lock() {
        *guard = Some(watcher);
    }
    Ok(())
}

#[tauri::command]
fn save_drafts(drafts: Vec<DraftEntry>) -> Result<(), String> {
    let Some(path) = default_drafts_path() else {
        return Err("无法定位本地数据目录".into());
    };
    save_drafts_to(&path, &drafts)
}

#[tauri::command]
fn load_drafts() -> Result<Vec<DraftEntry>, String> {
    let Some(path) = default_drafts_path() else {
        return Ok(Vec::new());
    };
    load_drafts_from(&path)
}

#[tauri::command]
fn clear_drafts() -> Result<(), String> {
    let Some(path) = default_drafts_path() else {
        return Ok(());
    };
    clear_drafts_at(&path)
}

#[tauri::command]
fn take_pending_files(state: State<'_, PendingFiles>) -> Vec<String> {
    state
        .0
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

#[tauri::command]
fn read_document(auth: State<'_, AuthorizedPaths>, path: String) -> Result<String, String> {
    let canon = auth.verify_read(&path)?;
    read_text_file(&canon.to_string_lossy())
}

#[tauri::command]
fn write_document(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    content: String,
) -> Result<(), String> {
    let canon = auth.verify_write(&path)?;
    write_text_file(&canon.to_string_lossy(), &content)
}

#[tauri::command]
fn list_workspace(
    auth: State<'_, AuthorizedPaths>,
    root: String,
) -> Result<Vec<FileNode>, String> {
    let canon = auth.verify_workspace_dir(&root)?;
    list_workspace_tree(&canon, 6)
}

#[tauri::command]
fn create_document(
    auth: State<'_, AuthorizedPaths>,
    dir: String,
    name: String,
) -> Result<String, String> {
    let canon_dir = auth.verify_workspace_dir(&dir)?;
    create_new_file(&canon_dir.to_string_lossy(), &name)
}

#[tauri::command]
fn create_folder(
    auth: State<'_, AuthorizedPaths>,
    dir: String,
    name: String,
) -> Result<String, String> {
    let canon_dir = auth.verify_workspace_dir(&dir)?;
    create_new_folder(&canon_dir.to_string_lossy(), &name)
}

#[tauri::command]
fn rename_document(
    auth: State<'_, AuthorizedPaths>,
    old_path: String,
    new_name: String,
) -> Result<String, String> {
    let canon_old = auth.verify_delete(&old_path)?;
    let new_path = rename_entry(&canon_old.to_string_lossy(), &new_name)?;
    if let Some(root) = auth.get_trusted_session().workspace_root {
        let _ = update_wikilinks_on_rename(&root, &canon_old, Path::new(&new_path));
    }
    Ok(new_path)
}

#[tauri::command]
fn delete_document(auth: State<'_, AuthorizedPaths>, path: String) -> Result<(), String> {
    let canon = auth.verify_delete(&path)?;
    delete_entry(&canon.to_string_lossy())?;
    auth.revoke_file(&canon);
    Ok(())
}

#[tauri::command]
fn close_document(auth: State<'_, AuthorizedPaths>, path: String) {
    auth.revoke_file(Path::new(&path));
}

#[tauri::command]
fn save_pasted_image(
    auth: State<'_, AuthorizedPaths>,
    doc_path: Option<String>,
    base64_data: String,
    ext: String,
) -> Result<String, String> {
    // Cap decoded image payload at ~25 MB base64 (~18 MB raw)
    if base64_data.len() > 25 * 1024 * 1024 {
        return Err("图片体积过大（上限 18 MB）".into());
    }
    let verified_doc = match doc_path {
        Some(ref p) => Some(auth.verify_write(p)?.to_string_lossy().to_string()),
        None => None,
    };
    save_image_asset(verified_doc.as_deref(), &base64_data, &ext)
}

#[tauri::command]
async fn search_in_workspace(
    auth: State<'_, AuthorizedPaths>,
    root: String,
    query: String,
) -> Result<Vec<SearchMatch>, String> {
    let canon = auth.verify_workspace_dir(&root)?.to_string_lossy().to_string();
    tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || ranked_search_workspace(&canon, &query, 150)),
    )
    .await
    .map_err(|_| "全文搜索超时".to_string())?
    .map_err(|e| format!("搜索任务异常: {e}"))?
}

#[tauri::command]
async fn analyze_links(
    auth: State<'_, AuthorizedPaths>,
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
    tokio::time::timeout(
        Duration::from_secs(10),
        tokio::task::spawn_blocking(move || {
            analyze_workspace_links(&canon_root, verified_active.as_deref(), &active_content)
        }),
    )
    .await
    .map_err(|_| "双链扫描超时".to_string())?
    .map_err(|e| format!("双链分析异常: {e}"))
}

#[tauri::command]
async fn git_file_history(
    auth: State<'_, AuthorizedPaths>,
    path: String,
) -> Result<GitStatusInfo, String> {
    let canon = auth.verify_read(&path)?.to_string_lossy().to_string();
    tokio::time::timeout(
        Duration::from_secs(12),
        tokio::task::spawn_blocking(move || file_history(&canon, 25)),
    )
    .await
    .map_err(|_| "Git 历史查询超时".to_string())?
    .map_err(|e| format!("Git 任务异常: {e}"))
}

#[tauri::command]
async fn git_file_diff(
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
    .map_err(|_| "Git Diff 查询超时".to_string())?
    .map_err(|e| format!("Git 任务异常: {e}"))?
}

#[tauri::command]
async fn git_quick_snapshot(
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
    .map_err(|_| "Git 快照提交超时（请检查是否存在交互式 Git Hook）".to_string())?
    .map_err(|e| format!("Git 任务异常: {e}"))?
}

#[tauri::command]
fn analyze_markdown(content: String) -> AnalysisResult {
    analyze_document(&content)
}

#[tauri::command]
fn render_markdown_html(content: String) -> String {
    render_html_fragment(&content)
}

#[tauri::command]
fn export_html_file(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    title: String,
    content: String,
    dark: bool,
) -> Result<(), String> {
    let canon = auth.verify_write(&path)?;
    let html = export_standalone_html(&title, &content, dark);
    write_text_file(&canon.to_string_lossy(), &html)
}

#[tauri::command]
async fn export_typst_file(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    title: String,
    content: String,
    doc_path: Option<String>,
) -> Result<String, String> {
    let canon = auth.verify_write(&path)?.to_string_lossy().to_string();
    let verified_doc = match doc_path {
        Some(ref p) => auth.verify_read(p).ok().map(|c| c.to_string_lossy().to_string()),
        None => None,
    };
    tokio::time::timeout(
        Duration::from_secs(30),
        tokio::task::spawn_blocking(move || {
            export_typst_or_pdf(&canon, &title, &content, verified_doc.as_deref())
        }),
    )
    .await
    .map_err(|_| "Typst 导出超时".to_string())?
    .map_err(|e| format!("Typst 导出任务异常: {e}"))?
}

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
        .manage(WorkspaceWatcher(Mutex::new(None)))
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
            clear_drafts,
            take_pending_files,
            read_document,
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
