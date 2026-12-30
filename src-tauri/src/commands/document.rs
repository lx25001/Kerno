use crate::drafts::{
    DraftEntry, DraftLoadReport, clear_drafts_at, default_drafts_path, load_drafts_from,
    load_drafts_report_from, save_drafts_to,
};
use crate::knowledge::{KnowledgeIndex, update_wikilinks_on_rename};
use crate::markdown::{AnalysisResult, analyze_document, render_html_fragment};
use crate::security::AuthorizedPaths;
use crate::workspace::{
    create_new_file, create_new_folder, delete_entry, file_mtime_ms, read_text_file, rename_entry,
    save_image_asset, write_text_file,
};
use std::path::Path;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn save_drafts(drafts: Vec<DraftEntry>) -> Result<(), String> {
    let Some(path) = default_drafts_path() else {
        return Err("[SAVE_FAILED] 无法定位本地数据目录".into());
    };
    save_drafts_to(&path, &drafts)
}

#[tauri::command]
pub fn load_drafts() -> Result<Vec<DraftEntry>, String> {
    let Some(path) = default_drafts_path() else {
        return Ok(Vec::new());
    };
    load_drafts_from(&path)
}

#[tauri::command]
pub fn load_drafts_report() -> Result<DraftLoadReport, String> {
    let Some(path) = default_drafts_path() else {
        return Ok(DraftLoadReport {
            drafts: Vec::new(),
            quarantined_corrupt_path: None,
        });
    };
    load_drafts_report_from(&path)
}

#[tauri::command]
pub fn clear_drafts() -> Result<(), String> {
    let Some(path) = default_drafts_path() else {
        return Ok(());
    };
    clear_drafts_at(&path)
}

#[tauri::command]
pub fn read_document(auth: State<'_, AuthorizedPaths>, path: String) -> Result<String, String> {
    let canon = auth.verify_read(&path)?;
    read_text_file(&canon.to_string_lossy())
}

#[tauri::command]
pub fn get_document_mtime(
    auth: State<'_, AuthorizedPaths>,
    path: String,
) -> Result<Option<u64>, String> {
    let canon = auth.verify_read(&path)?;
    Ok(file_mtime_ms(&canon))
}

#[tauri::command]
pub fn write_document(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    path: String,
    content: String,
) -> Result<(), String> {
    let canon = auth.verify_write(&path)?;
    write_text_file(&canon.to_string_lossy(), &content)?;
    kb.invalidate_file(&canon);
    Ok(())
}

#[tauri::command]
pub fn create_document(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    dir: String,
    name: String,
) -> Result<String, String> {
    let canon_dir = auth.verify_workspace_dir(&dir)?;
    let created = create_new_file(&canon_dir.to_string_lossy(), &name)?;
    kb.invalidate_file(Path::new(&created));
    Ok(created)
}

#[tauri::command]
pub fn create_folder(
    auth: State<'_, AuthorizedPaths>,
    dir: String,
    name: String,
) -> Result<String, String> {
    let canon_dir = auth.verify_workspace_dir(&dir)?;
    create_new_folder(&canon_dir.to_string_lossy(), &name)
}

#[tauri::command]
pub fn rename_document(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    old_path: String,
    new_name: String,
) -> Result<String, String> {
    let canon_old = auth.verify_delete(&old_path)?;
    let new_path = rename_entry(&canon_old.to_string_lossy(), &new_name)?;
    if let Some(root) = auth.get_trusted_session().workspace_root {
        let _ = update_wikilinks_on_rename(&root, &canon_old, Path::new(&new_path));
    }
    kb.invalidate_all();
    Ok(new_path)
}

#[tauri::command]
pub fn delete_document(
    auth: State<'_, AuthorizedPaths>,
    kb: State<'_, Arc<KnowledgeIndex>>,
    path: String,
) -> Result<(), String> {
    let canon = auth.verify_delete(&path)?;
    delete_entry(&canon.to_string_lossy())?;
    kb.remove_file(&canon);
    let _ = auth.revoke_file(&canon);
    Ok(())
}

#[tauri::command]
pub fn close_document(auth: State<'_, AuthorizedPaths>, path: String) -> Result<(), String> {
    auth.revoke_file(Path::new(&path))
}

#[tauri::command]
pub fn save_pasted_image(
    auth: State<'_, AuthorizedPaths>,
    doc_path: Option<String>,
    base64_data: String,
    ext: String,
) -> Result<String, String> {
    if base64_data.len() > 25 * 1024 * 1024 {
        return Err("[INVALID_INPUT] 图片体积过大（上限 18 MB）".into());
    }
    let verified_doc = match doc_path {
        Some(ref p) => Some(auth.verify_write(p)?.to_string_lossy().to_string()),
        None => None,
    };
    save_image_asset(verified_doc.as_deref(), &base64_data, &ext)
}

#[tauri::command]
pub fn analyze_markdown(content: String) -> AnalysisResult {
    analyze_document(&content)
}

#[tauri::command]
pub fn render_markdown_html(content: String) -> String {
    render_html_fragment(&content)
}
