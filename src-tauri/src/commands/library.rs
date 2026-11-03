//! Assistant and folder commands, including explicit destructive deletion.

use crate::{
    db::{self, AppResult, Assistant, AssistantInput, Folder},
    generation::delete_assistant_after_cancellation,
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub(crate) fn list_assistants(state: State<'_, AppState>) -> AppResult<Vec<Assistant>> {
    db::list_assistants(&state.db)
}

#[tauri::command]
pub(crate) fn save_assistant(
    state: State<'_, AppState>,
    input: AssistantInput,
) -> AppResult<Assistant> {
    db::save_assistant(&state.db, input)
}

#[tauri::command]
pub(crate) async fn delete_assistant(state: State<'_, AppState>, id: String) -> AppResult<()> {
    delete_assistant_after_cancellation(&state, &id, || db::delete_assistant(&state.db, &id)).await
}

#[tauri::command]
pub(crate) async fn delete_assistant_with_conversations(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    delete_assistant_after_cancellation(&state, &id, || {
        db::delete_assistant_with_conversations(&state.db, &id)?;
        state.attachments.cleanup(&state.db, false)
    })
    .await
}

#[tauri::command]
pub(crate) fn list_folders(state: State<'_, AppState>) -> AppResult<Vec<Folder>> {
    db::list_folders(&state.db)
}

#[tauri::command]
pub(crate) fn save_folder(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
) -> AppResult<Folder> {
    db::save_folder(&state.db, id, name)
}

#[tauri::command]
pub(crate) fn delete_folder(state: State<'_, AppState>, id: String) -> AppResult<()> {
    db::delete_folder(&state.db, &id)
}
