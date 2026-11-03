//! Draft attachment ingestion and saved-file previews.

use crate::{attachments, db::AppResult, state::AppState};
use base64::Engine;
use tauri::State;

#[tauri::command]
pub(crate) fn attachment_platform() -> bool {
    cfg!(target_os = "android")
}

#[tauri::command]
pub(crate) fn begin_attachment(
    state: State<'_, AppState>,
    name: String,
    size: u64,
) -> AppResult<String> {
    state.attachments.begin(name, size)
}

#[tauri::command]
pub(crate) fn append_attachment(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> AppResult<()> {
    let id = request
        .headers()
        .get("x-attachment-id")
        .and_then(|h| h.to_str().ok())
        .ok_or("Missing attachment upload identity")?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Binary attachment upload expected".into());
    };
    state.attachments.append(id, bytes)
}

#[tauri::command]
pub(crate) fn append_attachment_base64(
    state: State<'_, AppState>,
    id: String,
    data: String,
) -> AppResult<()> {
    use base64::Engine;
    if data.len() > attachments::limits().chunk_bytes.div_ceil(3) * 4 {
        return Err("Attachment chunk exceeds limit".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "Invalid attachment chunk")?;
    state.attachments.append(&id, &bytes)
}

#[tauri::command]
pub(crate) async fn finish_attachment(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<attachments::Attachment> {
    let store = state.attachments.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || store.finish(&db, &id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn abort_attachment(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.attachments.abort(&id)
}

#[tauri::command]
pub(crate) fn discard_attachments(state: State<'_, AppState>, ids: Vec<String>) -> AppResult<()> {
    state.attachments.discard(&state.db, &ids)
}

#[tauri::command]
pub(crate) async fn attachment_image(
    state: State<'_, AppState>,
    id: String,
    thumbnail: bool,
) -> AppResult<String> {
    let store = state.attachments.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || store.image_url(&db, &id, thumbnail))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn attachment_preview(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<String> {
    let store = state.attachments.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || preview(&store, &db, &id))
        .await
        .map_err(|e| e.to_string())?
}

fn preview(store: &attachments::Store, db: &crate::db::Db, id: &str) -> AppResult<String> {
    let attachment = attachments::get(db, id)?;
    let bytes = store.read(&attachment)?;
    if attachments::is_office(&attachment.kind) {
        attachments::extracted_text(db, id)
    } else if attachment.kind == "text" {
        String::from_utf8(bytes).map_err(|_| "Attachment is not UTF-8".into())
    } else if attachment.kind == "pdf" {
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    } else {
        Err("Use the image preview for this attachment".into())
    }
}
