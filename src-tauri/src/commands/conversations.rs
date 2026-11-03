//! Conversation navigation, history, branching and search commands.

use crate::{
    db::{self, AppResult, Conversation, ConversationPatch, Message},
    generation::{delete_after_cancellation, Reservation},
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub(crate) fn list_conversations(state: State<'_, AppState>) -> AppResult<Vec<Conversation>> {
    db::list_conversations(&state.db)
}

#[tauri::command]
pub(crate) fn update_conversation(
    state: State<'_, AppState>,
    id: String,
    patch: ConversationPatch,
) -> AppResult<Conversation> {
    let conversation = db::update_conversation(&state.db, &id, patch)?;
    db::remember_quick_route(&state.db, &conversation);
    Ok(conversation)
}

#[tauri::command]
pub(crate) async fn delete_conversation(state: State<'_, AppState>, id: String) -> AppResult<()> {
    delete_after_cancellation(&state, std::slice::from_ref(&id), || {
        db::delete_conversation(&state.db, &id)?;
        state.attachments.cleanup(&state.db, false)
    })
    .await
}

#[tauri::command]
pub(crate) fn branch_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: String,
    edited_content: Option<String>,
) -> AppResult<Conversation> {
    branch_prepared(&state, &conversation_id, &message_id, edited_content)
}

pub(super) fn branch_prepared(
    state: &AppState,
    conversation_id: &str,
    message_id: &str,
    edited_content: Option<String>,
) -> AppResult<Conversation> {
    let conversation = db::get_conversation(&state.db, conversation_id)?;
    let reservation = Reservation::new(
        &state.generations,
        conversation_id,
        conversation.assistant_id.as_deref(),
    )?;
    reservation.check_cancelled()?;
    match edited_content {
        Some(content) => {
            db::branch_with_edited_user_message(&state.db, conversation_id, message_id, &content)
        }
        None => db::branch_conversation(&state.db, conversation_id, message_id),
    }
}

#[tauri::command]
pub(crate) fn generation_result(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: String,
) -> AppResult<db::GenerationResult> {
    db::generation_result(&state.db, &conversation_id, &message_id)
}

#[tauri::command]
pub(crate) fn search_conversations(
    state: State<'_, AppState>,
    query: String,
    archived: bool,
    limit: u32,
    offset: u32,
) -> AppResult<Vec<db::SearchResult>> {
    db::search_conversations(&state.db, &query, archived, limit, offset)
}

#[tauri::command]
pub(crate) fn list_messages(
    state: State<'_, AppState>,
    conversation_id: String,
) -> AppResult<Vec<Message>> {
    db::list_messages(&state.db, &conversation_id)
}

#[tauri::command]
pub(crate) fn message_page(
    state: State<'_, AppState>,
    conversation_id: String,
    input: db::MessagePageInput,
) -> AppResult<db::MessagePage> {
    db::message_page(&state.db, &conversation_id, input)
}
