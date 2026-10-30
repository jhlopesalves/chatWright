//! Provider-specific model catalogue persistence.

use crate::db::{with_db, AppResult, Db};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub provider_id: String,
    pub id: String,
    pub name: String,
    pub context_length: Option<i64>,
    pub prompt_price: Option<String>,
    pub completion_price: Option<String>,
    pub supported_parameters: Vec<String>,
    pub reasoning: Option<serde_json::Value>,
    /// Local documentation knowledge, never a claim made by the Models API.
    pub responses_compatible: Option<bool>,
    pub fetched_at: String,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

fn model_row(row: &Row<'_>) -> rusqlite::Result<Model> {
    let params: String = row.get(6)?;
    Ok(Model {
        provider_id: row.get(0)?,
        id: row.get(1)?,
        name: row.get(2)?,
        context_length: row.get(3)?,
        prompt_price: row.get(4)?,
        completion_price: row.get(5)?,
        supported_parameters: serde_json::from_str(&params).unwrap_or_default(),
        fetched_at: row.get(7)?,
        reasoning: row
            .get::<_, Option<String>>(8)?
            .and_then(|text| serde_json::from_str(&text).ok()),
        responses_compatible: None,
        metadata: row
            .get::<_, Option<String>>(9)?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(|| serde_json::json!({})),
    })
}

pub fn list_models(db: &Db) -> AppResult<Vec<Model>> {
    with_db(db, |c| {
        let mut s = c.prepare("SELECT provider_id,id,name,context_length,prompt_price,completion_price,supported_parameters,fetched_at,reasoning,metadata FROM model_cache ORDER BY provider_id,name COLLATE NOCASE")?;
        let rows = s.query_map([], model_row)?.collect();
        rows
    })
}

pub fn replace_models(db: &Db, provider_id: &str, models: &[Model]) -> AppResult<()> {
    let mut connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM model_cache WHERE provider_id=?1",
        [provider_id],
    )
    .map_err(|e| e.to_string())?;
    for m in models {
        tx.execute("INSERT INTO model_cache(provider_id,id,name,context_length,prompt_price,completion_price,supported_parameters,fetched_at,reasoning,metadata) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![m.provider_id,m.id,m.name,m.context_length,m.prompt_price,m.completion_price,serde_json::to_string(&m.supported_parameters).unwrap_or_default(),m.fetched_at,m.reasoning.as_ref().map(ToString::to_string),m.metadata.to_string()]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}
