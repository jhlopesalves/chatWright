//! Provider catalogue refresh and capability annotation.

use crate::{
    db::{self, AppResult, Model},
    providers::{openai, openrouter},
    state::AppState,
};
use tauri::State;

#[tauri::command]
pub(crate) fn list_models(state: State<'_, AppState>) -> AppResult<Vec<Model>> {
    let mut models = db::list_models(&state.db)?;
    for model in &mut models {
        if model.provider_id == "openai" {
            openai::annotate_model(model);
        } else if model.provider_id == "openrouter" {
            openrouter::annotate_model(model);
        }
    }
    Ok(models)
}

#[tauri::command]
pub(crate) async fn refresh_models(
    state: State<'_, AppState>,
    provider_id: String,
) -> AppResult<Vec<Model>> {
    if !db::valid_provider(&provider_id) {
        return Err("Unknown provider".into());
    }
    let key = db::setting(&state.db, &format!("{provider_id}_api_key"))?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Add a {provider_id} API key in Settings first"))?;
    let models = match provider_id.as_str() {
        "openrouter" => openrouter::fetch_models(&state.client, &key).await?,
        "openai" => openai::fetch_models(&state.client, &key).await?,
        _ => unreachable!(),
    };
    db::replace_models(&state.db, &provider_id, &models)?;
    list_models(state)
}
