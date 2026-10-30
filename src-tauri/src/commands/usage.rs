//! Usage queries with frontend-supplied calendar boundaries.

use crate::{
    db::{self, AppResult, UsageSummary},
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub(crate) fn usage_summary(
    state: State<'_, AppState>,
    scope: String,
    conversation_id: Option<String>,
    since: Option<String>,
    until: Option<String>,
) -> AppResult<UsageSummary> {
    db::usage(
        &state.db,
        &scope,
        conversation_id.as_deref(),
        since.as_deref(),
        until.as_deref(),
    )
}
