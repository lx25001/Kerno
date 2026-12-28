mod export;
mod git;
mod knowledge;
mod markdown;
mod workspace;

use export::export_typst_or_pdf;
use git::{GitStatusInfo, file_diff, file_history, quick_snapshot};
use knowledge::{DocLinks, analyze_workspace_links, ranked_search_workspace};
use markdown::{AnalysisResult, analyze_document, export_standalone_html, render_html_fragment};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State, Theme, WebviewWindow, WindowEvent};
use workspace::{
    FileNode, PlatformInfo, SearchMatch, create_new_file, create_new_folder, delete_entry,
    is_supported_doc, list_workspace_tree, platform_info, read_text_file, rename_entry,
    save_image_asset, write_text_file,
};

struct PendingFiles(Mutex<Vec<String>>);
struct WorkspaceWatcher(Mutex<Option<RecommendedWatcher>>);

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

fn push_and_emit_files(app: &AppHandle, files: Vec<String>) {
    if files.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<PendingFiles>() {
        if let Ok(mut guard) = state.0.lock() {
            for f in &files {
                if !guard.contains(f) {
                    guard.push(f.clone());
                }
            }
        }
    }
    let _ = app.emit("kerno://open-files", files);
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
    {
        if let Ok(val) = key.get_value::<u32, _>("AppsUseLightTheme") {
            return if val == 0 {
                "dark".to_string()
            } else {
                "light".to_string()
            };
        }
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
        ) {
            if let Ok(prog_id) = uc.get_value::<String, _>("ProgId") {
                return prog_id.to_ascii_lowercase().contains("kerno");
            }
        }
        if let Ok(md_key) = hkcu.open_subkey("Software\\Classes\\.md") {
            if let Ok(val) = md_key.get_value::<String, _>("") {
                return val.to_ascii_lowercase().contains("kerno");
            }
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
        use std::os::windows::process::CommandExt;
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;

        // Ensure HKCU OpenWith registration exists even for portable exe runs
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
            if let Ok((ow, _)) = hkcu.create_subkey("Software\\Classes\\.md\\OpenWithProgids") {
                let _ = ow.set_value("Kerno.Markdown", &"");
            }
        }

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:defaultapps"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("无法打开默认应用设置: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:"))
    {
        return Err("仅支持打开 http/https/mailto 链接".into());
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("打开链接失败: {e}"))?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("打开链接失败: {e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("打开链接失败: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
fn watch_directory(
    app: AppHandle,
    watcher_state: State<'_, WorkspaceWatcher>,
    root: String,
) -> Result<(), String> {
    let target = Path::new(&root);
    if !target.exists() {
        return Err("目录不存在".into());
    }

    let app_handle = app.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            match event.kind {
                EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_) => {
                    let paths: Vec<String> = event
                        .paths
                        .into_iter()
                        .filter(|p| is_supported_doc(p))
                        .map(|p| p.to_string_lossy().to_string())
                        .collect();
                    if !paths.is_empty() {
                        let _ = app_handle.emit("kerno://file-changed", paths);
                    }
                }
                _ => {}
            }
        }
    })
    .map_err(|e| format!("初始化目录监听失败: {e}"))?;

    watcher
        .watch(target, RecursiveMode::Recursive)
        .map_err(|e| format!("监听目录失败: {e}"))?;

    if let Ok(mut guard) = watcher_state.0.lock() {
        *guard = Some(watcher);
    }
    Ok(())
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
fn read_document(path: String) -> Result<String, String> {
    read_text_file(&path)
}

#[tauri::command]
fn write_document(path: String, content: String) -> Result<(), String> {
    write_text_file(&path, &content)
}

#[tauri::command]
fn list_workspace(root: String) -> Result<Vec<FileNode>, String> {
    list_workspace_tree(Path::new(&root), 6)
}

#[tauri::command]
fn create_document(dir: String, name: String) -> Result<String, String> {
    create_new_file(&dir, &name)
}

#[tauri::command]
fn create_folder(dir: String, name: String) -> Result<String, String> {
    create_new_folder(&dir, &name)
}

#[tauri::command]
fn rename_document(old_path: String, new_name: String) -> Result<String, String> {
    rename_entry(&old_path, &new_name)
}

#[tauri::command]
fn delete_document(path: String) -> Result<(), String> {
    delete_entry(&path)
}

#[tauri::command]
fn save_pasted_image(
    doc_path: Option<String>,
    base64_data: String,
    ext: String,
) -> Result<String, String> {
    save_image_asset(doc_path.as_deref(), &base64_data, &ext)
}

#[tauri::command]
fn search_in_workspace(root: String, query: String) -> Result<Vec<SearchMatch>, String> {
    ranked_search_workspace(&root, &query, 150)
}

#[tauri::command]
fn analyze_links(
    root: String,
    active_path: Option<String>,
    active_content: String,
) -> DocLinks {
    analyze_workspace_links(&root, active_path.as_deref(), &active_content)
}

#[tauri::command]
fn git_file_history(path: String) -> GitStatusInfo {
    file_history(&path, 25)
}

#[tauri::command]
fn git_file_diff(path: String, commit_hash: Option<String>) -> Result<String, String> {
    file_diff(&path, commit_hash.as_deref())
}

#[tauri::command]
fn git_quick_snapshot(path: String, message: String) -> Result<String, String> {
    quick_snapshot(&path, &message)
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
fn export_html_file(path: String, title: String, content: String, dark: bool) -> Result<(), String> {
    let html = export_standalone_html(&title, &content, dark);
    write_text_file(&path, &html)
}

#[tauri::command]
fn export_typst_file(path: String, title: String, content: String) -> Result<String, String> {
    export_typst_or_pdf(&path, &title, &content)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let startup_files = extract_file_args(std::env::args());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let files = extract_file_args(args);
            push_and_emit_files(app, files);
        }))
        .manage(PendingFiles(Mutex::new(startup_files)))
        .manage(WorkspaceWatcher(Mutex::new(None)))
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                {
                    let _ = window.set_decorations(false);
                }
                let app_handle = app.handle().clone();
                let win_clone = window.clone();
                window.on_window_event(move |event| {
                    if let WindowEvent::ThemeChanged(_) = event {
                        let os_theme = detect_os_theme(&win_clone);
                        let _ = app_handle.emit("kerno://system-theme-changed", os_theme);
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_platform_info,
            get_system_theme,
            set_window_theme,
            is_default_markdown_app,
            open_default_apps_settings,
            open_external_url,
            watch_directory,
            take_pending_files,
            read_document,
            write_document,
            list_workspace,
            create_document,
            create_folder,
            rename_document,
            delete_document,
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
            push_and_emit_files(_app_handle, files);
        }
    });
}
