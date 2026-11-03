//! Application settings and independent provider credentials.

use crate::{
    db::{self, AppResult},
    state::AppState,
};
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    personal_instructions: String,
    monthly_budget: Option<f64>,
    has_openrouter_key: bool,
    has_openai_key: bool,
    openrouter_search_engine: String,
    max_web_tool_calls: i64,
}

#[tauri::command]
pub(crate) fn get_settings(state: State<'_, AppState>) -> AppResult<Settings> {
    let budget = db::setting(&state.db, "monthly_budget")?.and_then(|s| s.parse().ok());
    let web = db::web_settings(&state.db)?;
    Ok(Settings {
        personal_instructions: db::setting(&state.db, "personal_instructions")?.unwrap_or_default(),
        monthly_budget: budget,
        has_openrouter_key: db::setting(&state.db, "openrouter_api_key")?
            .is_some_and(|k| !k.is_empty()),
        has_openai_key: db::setting(&state.db, "openai_api_key")?.is_some_and(|k| !k.is_empty()),
        openrouter_search_engine: web.openrouter_search_engine,
        max_web_tool_calls: web.max_tool_calls,
    })
}

#[tauri::command]
pub(crate) fn save_settings(
    state: State<'_, AppState>,
    personal_instructions: String,
    monthly_budget: Option<f64>,
    openrouter_key: Option<String>,
    openai_key: Option<String>,
    openrouter_search_engine: Option<String>,
    max_web_tool_calls: Option<i64>,
) -> AppResult<Settings> {
    let mut web = db::web_settings(&state.db)?;
    if let Some(engine) = openrouter_search_engine {
        web.openrouter_search_engine = engine;
    }
    if let Some(limit) = max_web_tool_calls {
        web.max_tool_calls = limit;
    }
    db::save_settings(
        &state.db,
        &personal_instructions,
        monthly_budget,
        openrouter_key.as_deref(),
        openai_key.as_deref(),
        &web,
    )?;
    get_settings(state)
}
