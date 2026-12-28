use crate::export::export_typst_or_pdf;
use crate::markdown::export_standalone_html;
use crate::security::AuthorizedPaths;
use crate::workspace::write_text_file;
use std::time::Duration;
use tauri::State;

#[tauri::command]
pub fn export_html_file(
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
pub async fn export_typst_file(
    auth: State<'_, AuthorizedPaths>,
    path: String,
    title: String,
    content: String,
    doc_path: Option<String>,
) -> Result<String, String> {
    let canon = auth.verify_write(&path)?.to_string_lossy().to_string();
    let verified_doc = match doc_path {
        Some(ref p) => auth
            .verify_read(p)
            .ok()
            .map(|c| c.to_string_lossy().to_string()),
        None => None,
    };
    tokio::time::timeout(
        Duration::from_secs(30),
        tokio::task::spawn_blocking(move || {
            export_typst_or_pdf(&canon, &title, &content, verified_doc.as_deref())
        }),
    )
    .await
    .map_err(|_| "[TIMEOUT] Typst 导出超时".to_string())?
    .map_err(|e| format!("[EXPORT_FAILED] Typst 导出任务异常: {e}"))?
}
