//! Assistant persistence and explicit destructive deletion.

use crate::db::{new_id, now, valid_provider, with_db, AppResult, Db};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    pub id: String,
    pub name: String,
    pub description: String,
    pub avatar: String,
    pub instructions: String,
    pub provider_id: String,
    pub model_id: String,
    pub generation_settings: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssistantInput {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub instructions: String,
    pub provider_id: String,
    pub model_id: String,
    #[serde(default)]
    pub generation_settings: serde_json::Value,
}

fn assistant_row(row: &Row<'_>) -> rusqlite::Result<Assistant> {
    let settings: String = row.get(7)?;
    Ok(Assistant {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        avatar: row.get(3)?,
        instructions: row.get(4)?,
        provider_id: row.get(5)?,
        model_id: row.get(6)?,
        generation_settings: serde_json::from_str(&settings).unwrap_or_default(),
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

const ASSISTANT_COLUMNS: &str =
    "id,name,description,avatar,instructions,provider_id,model_id,generation_settings,created_at,updated_at";

pub fn list_assistants(db: &Db) -> AppResult<Vec<Assistant>> {
    with_db(db, |c| {
        let mut stmt = c.prepare(&format!(
            "SELECT {ASSISTANT_COLUMNS} FROM assistants ORDER BY name COLLATE NOCASE"
        ))?;
        let rows = stmt.query_map([], assistant_row)?.collect();
        rows
    })
}

pub fn get_assistant(db: &Db, id: &str) -> AppResult<Assistant> {
    with_db(db, |c| {
        c.query_row(
            &format!("SELECT {ASSISTANT_COLUMNS} FROM assistants WHERE id=?1"),
            [id],
            assistant_row,
        )
    })
}

pub fn save_assistant(db: &Db, input: AssistantInput) -> AppResult<Assistant> {
    if input.name.trim().is_empty()
        || input.model_id.trim().is_empty()
        || !valid_provider(&input.provider_id)
    {
        return Err("Assistant name and model are required".into());
    }
    if !input.generation_settings.is_object() && !input.generation_settings.is_null() {
        return Err("Invalid generation settings".into());
    }
    let id = input.id.unwrap_or_else(new_id);
    let time = now();
    let settings = input.generation_settings.to_string();
    with_db(db, |c| {
        c.execute("INSERT INTO assistants (id,name,description,avatar,instructions,provider_id,model_id,generation_settings,created_at,updated_at)
            VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)
            ON CONFLICT(id) DO UPDATE SET name=excluded.name,description=excluded.description,avatar=excluded.avatar,
            instructions=excluded.instructions,provider_id=excluded.provider_id,model_id=excluded.model_id,generation_settings=excluded.generation_settings,updated_at=excluded.updated_at",
            params![id,input.name.trim(),input.description,input.avatar,input.instructions,input.provider_id,input.model_id,settings,time])?;
        c.query_row(
            &format!("SELECT {ASSISTANT_COLUMNS} FROM assistants WHERE id=?1"),
            [&id],
            assistant_row,
        )
    })
}

pub fn delete_assistant(db: &Db, id: &str) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("DELETE FROM assistants WHERE id=?1", [id])?;
        Ok(())
    })
}

pub fn delete_assistant_with_conversations(db: &Db, id: &str) -> AppResult<()> {
    let mut connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    let transaction = connection.transaction().map_err(|e| e.to_string())?;
    transaction
        .execute("DELETE FROM conversations WHERE assistant_id=?1", [id])
        .map_err(|e| e.to_string())?;
    transaction
        .execute("DELETE FROM assistants WHERE id=?1", [id])
        .map_err(|e| e.to_string())?;
    transaction.commit().map_err(|e| e.to_string())
}
