use crate::security::{AuthorizedPaths, TrustedSession, open_url_safely};
use crate::workspace::{PlatformInfo, platform_info};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State, Theme, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

pub struct PendingFiles(pub Mutex<Vec<String>>);

pub fn grant_asset_dir(app: &AppHandle, dir: &Path) {
    if dir.is_dir() {
        let _ = app.asset_protocol_scope().allow_directory(dir, true);
    }
}

pub fn extract_file_args<I, S>(args: I) -> Vec<String>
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

pub fn authorize_and_emit_files(app: &AppHandle, files: Vec<String>) {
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
pub fn detect_os_theme(window: &WebviewWindow) -> String {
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
pub fn detect_os_theme(window: &WebviewWindow) -> String {
    match window.theme() {
        Ok(Theme::Dark) => "dark".to_string(),
        _ => "light".to_string(),
    }
}

#[tauri::command]
pub fn get_platform_info() -> PlatformInfo {
    platform_info()
}

#[tauri::command]
pub fn get_trusted_session(app: AppHandle, auth: State<'_, AuthorizedPaths>) -> TrustedSession {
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
pub fn get_system_theme(window: WebviewWindow) -> String {
    detect_os_theme(&window)
}

#[tauri::command]
pub fn set_window_theme(window: WebviewWindow, mode: String) -> Result<String, String> {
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
pub fn is_default_markdown_app() -> bool {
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
pub fn open_default_apps_settings() -> Result<(), String> {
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
pub fn open_external_url(url: String) -> Result<(), String> {
    open_url_safely(&url)
}

#[tauri::command]
pub fn take_pending_files(state: State<'_, PendingFiles>) -> Vec<String> {
    state
        .0
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

#[tauri::command]
pub async fn pick_and_authorize_file(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
) -> Result<Option<String>, String> {
    let app_clone = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_clone
            .dialog()
            .file()
            .add_filter(
                "Markdown",
                &["md", "markdown", "mdown", "mkd", "txt", "mdx"],
            )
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
pub async fn pick_and_authorize_folder(
    app: AppHandle,
    auth: State<'_, AuthorizedPaths>,
) -> Result<Option<String>, String> {
    let app_clone = app.clone();
    let picked =
        tokio::task::spawn_blocking(move || app_clone.dialog().file().blocking_pick_folder())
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
pub async fn pick_and_authorize_save_path(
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
            _ => dialog.add_filter("Markdown Document", &["md", "markdown", "txt", "mdx"]),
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
