//! Conversation navigation, history, branching and search commands.

use crate::{
    db::{self, AppResult, Conversation, ConversationPatch, Message},
    generation::delete_after_cancellation,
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
    if conversation.assistant_id.is_none() {
        db::set_setting(
            &state.db,
            "quick_chat_route",
            &format!("{}\n{}", conversation.provider_id, conversation.model_id),
        )?;
    }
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
    // Same generation guard and lock order as send/deletion: the source snapshot
    // cannot interleave with a newly registered generation or destructive delete.
    let generations = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed")?;
    generations.can_branch(&conversation_id)?;
    match edited_content {
        Some(content) => {
            db::branch_with_edited_user_message(&state.db, &conversation_id, &message_id, &content)
        }
        None => db::branch_conversation(&state.db, &conversation_id, &message_id),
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
