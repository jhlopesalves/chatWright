use std::{collections::HashMap, path::Path, sync::Mutex};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub type Db = Mutex<Connection>;
pub type AppResult<T> = Result<T, String>;

pub fn now() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn valid_provider(id: &str) -> bool {
    matches!(id, "openrouter" | "openai")
}

pub fn open(path: &Path) -> AppResult<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let connection = Connection::open(path).map_err(|e| e.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
        .map_err(|e| e.to_string())?;
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if version < 1 {
        connection
            .execute_batch(include_str!("../migrations/001_initial.sql"))
            .map_err(|e| e.to_string())?;
        connection
            .pragma_update(None, "user_version", 1)
            .map_err(|e| e.to_string())?;
    }
    if version < 2 {
        connection
            .execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
            .map_err(|e| e.to_string())?;
        connection
            .pragma_update(None, "user_version", 2)
            .map_err(|e| e.to_string())?;
    }
    if version < 3 {
        connection
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| e.to_string())?;
        let migration = connection.execute_batch(include_str!("../migrations/003_providers.sql"));
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| e.to_string())?;
        migration.map_err(|e| e.to_string())?;
        let violations: i64 = connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Provider migration left invalid foreign keys".into());
        }
        connection
            .pragma_update(None, "user_version", 3)
            .map_err(|e| e.to_string())?;
    }
    if version < 4 {
        // SQLite cannot alter an existing foreign-key action. Rebuild under one
        // transaction while foreign-key enforcement is temporarily disabled.
        connection
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| e.to_string())?;
        let migration = connection.execute_batch(include_str!(
            "../migrations/004_preserve_assistant_chats.sql"
        ));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| e.to_string())?;
        migration.map_err(|e| e.to_string())?;
        let violations: i64 = connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Assistant migration left invalid foreign keys".into());
        }
    }
    if version < 5 {
        connection
            .execute_batch(include_str!("../migrations/005_model_intelligence.sql"))
            .map_err(|e| e.to_string())?;
    }
    if version < 6 {
        connection
            .execute_batch(include_str!(
                "../migrations/006_attachments_and_branches.sql"
            ))
            .map_err(|e| e.to_string())?;
    }
    if version < 7 {
        let migration = connection.execute_batch(include_str!("../migrations/007_web_access.sql"));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    if version < 8 {
        let migration = connection.execute_batch(include_str!("../migrations/008_search.sql"));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    Ok(Mutex::new(connection))
}

pub fn with_db<T>(db: &Db, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> AppResult<T> {
    let connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    f(&connection).map_err(|e| e.to_string())
}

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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub created_at: String,
}

fn folder_row(row: &Row<'_>) -> rusqlite::Result<Folder> {
    Ok(Folder {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
    })
}

pub fn list_folders(db: &Db) -> AppResult<Vec<Folder>> {
    with_db(db, |c| {
        let mut s =
            c.prepare("SELECT id,name,created_at FROM folders ORDER BY name COLLATE NOCASE")?;
        let rows = s.query_map([], folder_row)?.collect();
        rows
    })
}

pub fn save_folder(db: &Db, id: Option<String>, name: String) -> AppResult<Folder> {
    if name.trim().is_empty() {
        return Err("Folder name is required".into());
    }
    let id = id.unwrap_or_else(new_id);
    let time = now();
    with_db(db, |c| {
        c.execute("INSERT INTO folders(id,name,created_at) VALUES (?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=excluded.name", params![id,name.trim(),time])?;
        c.query_row(
            "SELECT id,name,created_at FROM folders WHERE id=?1",
            [&id],
            folder_row,
        )
    })
}

pub fn delete_folder(db: &Db, id: &str) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("DELETE FROM folders WHERE id=?1", [id])?;
        Ok(())
    })
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    pub assistant_id: Option<String>,
    pub title: String,
    pub folder_id: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub provider_id: String,
    pub model_id: String,
    pub generation_settings: serde_json::Value,
    pub web_mode: String,
    pub created_at: String,
    pub updated_at: String,
    pub branched_from_conversation_id: Option<String>,
    pub branched_from_message_id: Option<String>,
}

fn conversation_row(row: &Row<'_>) -> rusqlite::Result<Conversation> {
    let settings: String = row.get(8)?;
    Ok(Conversation {
        id: row.get(0)?,
        assistant_id: row.get(1)?,
        title: row.get(2)?,
        folder_id: row.get(3)?,
        pinned: row.get(4)?,
        archived: row.get(5)?,
        provider_id: row.get(6)?,
        model_id: row.get(7)?,
        generation_settings: serde_json::from_str(&settings).unwrap_or_default(),
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        branched_from_conversation_id: row.get(11)?,
        branched_from_message_id: row.get(12)?,
        web_mode: row.get(13)?,
    })
}
const CONVERSATION_COLUMNS: &str = "id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at,branched_from_conversation_id,branched_from_message_id,web_mode";

pub fn list_conversations(db: &Db) -> AppResult<Vec<Conversation>> {
    with_db(db, |c| {
        let mut s = c.prepare(&format!(
            "SELECT {CONVERSATION_COLUMNS} FROM conversations ORDER BY pinned DESC,updated_at DESC"
        ))?;
        let rows = s.query_map([], conversation_row)?.collect();
        rows
    })
}

pub fn get_conversation(db: &Db, id: &str) -> AppResult<Conversation> {
    with_db(db, |c| {
        c.query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [id],
            conversation_row,
        )
    })
}

#[cfg(test)]
pub fn create_conversation(
    db: &Db,
    assistant_id: Option<&str>,
    route: Option<(&str, &str)>,
) -> AppResult<Conversation> {
    let assistant = assistant_id.map(|id| get_assistant(db, id)).transpose()?;
    let (provider_id, model_id, settings) = if let Some(assistant) = &assistant {
        (
            &assistant.provider_id[..],
            &assistant.model_id[..],
            assistant.generation_settings.clone(),
        )
    } else if let Some((provider, model)) = route {
        (provider, model, serde_json::json!({}))
    } else {
        return Err("Choose a provider and model for the new chat".into());
    };
    if !valid_provider(provider_id) || model_id.trim().is_empty() {
        return Err("Choose a valid provider and model".into());
    }
    let id = new_id();
    let time = now();
    with_db(db, |c| {
        c.execute("INSERT INTO conversations(id,assistant_id,provider_id,model_id,generation_settings,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?6)", params![id,assistant_id,provider_id,model_id,settings.to_string(),time])?;
        c.query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [&id],
            conversation_row,
        )
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartChatInput {
    pub assistant_id: Option<String>,
    pub folder_id: Option<String>,
    pub provider_id: String,
    pub model_id: String,
    pub generation_settings: serde_json::Value,
    #[serde(default = "default_web_mode")]
    pub web_mode: String,
}

fn default_web_mode() -> String {
    "off".into()
}

fn validate_web_mode(mode: &str) -> AppResult<()> {
    if !matches!(mode, "off" | "auto") {
        return Err("Web mode must be Off or Auto".into());
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartedChat {
    pub conversation: Conversation,
    pub user: Message,
}

/// Save a pending chat and its first turn in one transaction, so a failed insert
/// cannot leave an empty conversation behind.
#[cfg(test)]
pub fn start_chat(db: &Db, input: StartChatInput, content: &str) -> AppResult<StartedChat> {
    start_chat_with_attachments(db, input, content, &[])
}

pub fn start_chat_with_attachments(
    db: &Db,
    input: StartChatInput,
    content: &str,
    attachment_ids: &[String],
) -> AppResult<StartedChat> {
    if content.trim().is_empty() && attachment_ids.is_empty() {
        return Err("Message is empty".into());
    }
    if !valid_provider(&input.provider_id) || input.model_id.trim().is_empty() {
        return Err("Choose a valid provider and model".into());
    }
    if !input.generation_settings.is_object() {
        return Err("Invalid generation settings".into());
    }
    validate_web_mode(&input.web_mode)?;
    let id = new_id();
    let user_id = new_id();
    let time = now();
    let title_source = if content.trim().is_empty() {
        "Attached files"
    } else {
        content
    };
    let title = title_source
        .trim()
        .chars()
        .take(56)
        .collect::<String>()
        .replace('\n', " ");
    let mut connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    let transaction = connection.transaction().map_err(|e| e.to_string())?;
    transaction
        .execute(
            "INSERT INTO conversations(id,assistant_id,title,folder_id,provider_id,model_id,generation_settings,created_at,updated_at,web_mode)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8,?9)",
            params![id,input.assistant_id,title,input.folder_id,input.provider_id,input.model_id,input.generation_settings.to_string(),time,input.web_mode],
        )
        .map_err(|e| e.to_string())?;
    transaction
        .execute(
            "INSERT INTO messages(id,conversation_id,role,content,status,created_at)
             VALUES (?1,?2,'user',?3,'complete',?4)",
            params![user_id, id, content.trim(), time],
        )
        .map_err(|e| e.to_string())?;
    crate::attachments::link(&transaction, &user_id, attachment_ids)?;
    let conversation = transaction
        .query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [&id],
            conversation_row,
        )
        .map_err(|e| e.to_string())?;
    let mut user = transaction
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id=?1"),
            [&user_id],
            message_row,
        )
        .map_err(|e| e.to_string())?;
    user.attachments = crate::attachments::message_attachments(&transaction, &user_id)
        .map_err(|e| e.to_string())?;
    transaction.commit().map_err(|e| e.to_string())?;
    Ok(StartedChat { conversation, user })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationPatch {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "folder_patch")]
    pub folder_id: Option<Option<String>>,
    pub pinned: Option<bool>,
    pub archived: Option<bool>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub generation_settings: Option<serde_json::Value>,
    pub web_mode: Option<String>,
}

/// An omitted folder leaves assignment unchanged; explicit null removes it.
/// Serde's ordinary nested Option mapping otherwise collapses both to None.
fn folder_patch<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

pub fn update_conversation(db: &Db, id: &str, patch: ConversationPatch) -> AppResult<Conversation> {
    let mut old = get_conversation(db, id)?;
    if let Some(title) = patch.title {
        if title.trim().is_empty() {
            return Err("Title is required".into());
        }
        old.title = title.trim().into();
    }
    if let Some(folder) = patch.folder_id {
        old.folder_id = folder;
    }
    if let Some(pinned) = patch.pinned {
        old.pinned = pinned;
    }
    if let Some(archived) = patch.archived {
        old.archived = archived;
    }
    if let Some(provider) = patch.provider_id {
        if !valid_provider(&provider) {
            return Err("Unknown provider".into());
        }
        old.provider_id = provider;
    }
    if let Some(model) = patch.model_id {
        if model.trim().is_empty() {
            return Err("Model is required".into());
        }
        old.model_id = model;
    }
    if let Some(settings) = patch.generation_settings {
        if !settings.is_object() {
            return Err("Invalid settings".into());
        }
        old.generation_settings = settings;
    }
    if let Some(web_mode) = patch.web_mode {
        validate_web_mode(&web_mode)?;
        old.web_mode = web_mode;
    }
    let time = now();
    with_db(db, |c| {
        c.execute("UPDATE conversations SET title=?2,folder_id=?3,pinned=?4,archived=?5,provider_id=?6,model_id=?7,generation_settings=?8,updated_at=?9,web_mode=?10 WHERE id=?1",
            params![id,old.title,old.folder_id,old.pinned,old.archived,old.provider_id,old.model_id,old.generation_settings.to_string(),time,old.web_mode])?;
        c.query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [id],
            conversation_row,
        )
    })
}

pub fn delete_conversation(db: &Db, id: &str) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("DELETE FROM conversations WHERE id=?1", [id])?;
        Ok(())
    })
}

/// Copy exactly the canonical prefix ending at a stable persisted identity.
/// No timestamp-only cut-off: equal timestamps use the same rowid ordering as
/// list_messages. A branch has its own rows but shares attachment entities.
pub fn branch_conversation(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
) -> AppResult<Conversation> {
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let source = tx
        .query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [conversation_id],
            conversation_row,
        )
        .map_err(|e| e.to_string())?;
    let history =
        load_messages(&tx, "conversation_id", conversation_id).map_err(|e| e.to_string())?;
    let end = history
        .iter()
        .position(|m| m.id == message_id)
        .ok_or("Branch point does not belong to this conversation")?;
    if history[end].status != "complete" {
        return Err("Only stable completed messages can be branch points".into());
    }
    let id = new_id();
    tx.execute("INSERT INTO conversations(id,assistant_id,title,folder_id,provider_id,model_id,generation_settings,created_at,updated_at,branched_from_conversation_id,branched_from_message_id,web_mode) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8,?9,?10,?11)", params![id,source.assistant_id,format!("{} (branch)",source.title),source.folder_id,source.provider_id,source.model_id,source.generation_settings.to_string(),now(),conversation_id,message_id,source.web_mode]).map_err(|e| e.to_string())?;
    for message in &history[..=end] {
        let copied_id = new_id();
        tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,provider_state,error,history_copy) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1)", params![copied_id,id,message.role,message.content,message.status,message.created_at,message.provider_id,message.model_id,message.provider_state,message.error]).map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO message_attachments(message_id,attachment_id,position) SELECT ?1,attachment_id,position FROM message_attachments WHERE message_id=?2", params![copied_id,message.id]).map_err(|e| e.to_string())?;
        if let Some(mut web) = message.web.clone() {
            // The visible provenance is copied; the request was already charged
            // to its original message. Copied history never creates consumption.
            web.cost = crate::web::WebCost::default();
            save_message_web(&tx, &copied_id, &web).map_err(|e| e.to_string())?;
        }
    }
    let branch = tx
        .query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [&id],
            conversation_row,
        )
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(branch)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub status: String,
    pub created_at: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub cached_input_tokens: Option<i64>,
    pub cache_write_input_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub service_tier: Option<String>,
    pub reported_cost_usd: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
    pub cost_source: Option<String>,
    pub pricing_snapshot: Option<serde_json::Value>,
    pub request_id: Option<String>,
    pub error: Option<String>,
    pub attachments: Vec<crate::attachments::Attachment>,
    pub history_copy: bool,
    pub web: Option<crate::web::WebResult>,
    /// Request-only structured content; never stored or returned to the webview.
    #[serde(skip_serializing)]
    pub input_content: Option<serde_json::Value>,
    #[serde(skip_serializing)]
    pub provider_state: Option<String>,
}

fn message_row(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        conversation_id: row.get(1)?,
        role: row.get(2)?,
        content: row.get(3)?,
        status: row.get(4)?,
        created_at: row.get(5)?,
        provider_id: row.get(6)?,
        model_id: row.get(7)?,
        prompt_tokens: row.get(8)?,
        completion_tokens: row.get(9)?,
        reasoning_tokens: row.get(10)?,
        cost_usd: row.get(11)?,
        request_id: row.get(12)?,
        error: row.get(13)?,
        provider_state: row.get(14)?,
        cached_input_tokens: row.get(15)?,
        cache_write_input_tokens: row.get(16)?,
        total_tokens: row.get(17)?,
        service_tier: row.get(18)?,
        reported_cost_usd: row.get(19)?,
        estimated_cost_usd: row.get(20)?,
        cost_source: row.get(21)?,
        attachments: Vec::new(),
        history_copy: row.get(23)?,
        web: None,
        input_content: None,
        pricing_snapshot: row
            .get::<_, Option<String>>(22)?
            .and_then(|text| serde_json::from_str(&text).ok()),
    })
}
const MESSAGE_COLUMNS: &str = "id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cost_usd,request_id,error,provider_state,cached_input_tokens,cache_write_input_tokens,total_tokens,service_tier,reported_cost_usd,estimated_cost_usd,cost_source,pricing_snapshot,history_copy";

pub fn draft_message(
    conversation_id: &str,
    content: &str,
    attachments: Vec<crate::attachments::Attachment>,
) -> Message {
    Message {
        id: new_id(),
        conversation_id: conversation_id.into(),
        role: "user".into(),
        content: content.into(),
        status: "complete".into(),
        created_at: now(),
        provider_id: None,
        model_id: None,
        prompt_tokens: None,
        completion_tokens: None,
        reasoning_tokens: None,
        cost_usd: None,
        cached_input_tokens: None,
        cache_write_input_tokens: None,
        total_tokens: None,
        service_tier: None,
        reported_cost_usd: None,
        estimated_cost_usd: None,
        cost_source: None,
        pricing_snapshot: None,
        request_id: None,
        error: None,
        provider_state: None,
        attachments,
        history_copy: false,
        web: None,
        input_content: None,
    }
}

pub fn insert_user_message(
    db: &Db,
    conversation_id: &str,
    content: &str,
    ids: &[String],
) -> AppResult<Message> {
    if content.trim().is_empty() && ids.is_empty() {
        return Err("Message is empty".into());
    }
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let id = new_id();
    tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES (?1,?2,'user',?3,'complete',?4)", params![id,conversation_id,content,now()]).map_err(|e| e.to_string())?;
    crate::attachments::link(&tx, &id, ids)?;
    tx.execute(
        "UPDATE conversations SET updated_at=?2 WHERE id=?1",
        params![conversation_id, now()],
    )
    .map_err(|e| e.to_string())?;
    let mut message = tx
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id=?1"),
            [&id],
            message_row,
        )
        .map_err(|e| e.to_string())?;
    message.attachments =
        crate::attachments::message_attachments(&tx, &id).map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(message)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryInput {
    pub kind: String,
    pub original_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<Message>,
    pub has_more_before: bool,
    pub has_more_after: bool,
    pub before_cursor: Option<String>,
    pub after_cursor: Option<String>,
    /// One representative of each attachment kind in request history, including
    /// unloaded turns. Model compatibility must not depend on the viewport.
    pub history_input: Vec<HistoryInput>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePageInput {
    pub before: Option<String>,
    pub after: Option<String>,
    pub around: Option<String>,
    pub limit: Option<u32>,
}

/// Six SELECTs for a non-empty selection, for full provider history, one result,
/// or a UI window. Reuse the bounded ID subquery for each relation, avoiding
/// parameter limits and join multiplication. SQL fragments are internal only.
fn load_selection(
    c: &Connection,
    selected: &str,
    bindings: &[&dyn rusqlite::ToSql],
    window: bool,
) -> rusqlite::Result<MessagePage> {
    use crate::web::{Citation, WebActivity, WebSource};
    let boundaries = if window {
        format!("EXISTS(SELECT 1 FROM messages b WHERE b.conversation_id=?1 AND (b.created_at,b.rowid)<(SELECT created_at,rowid FROM messages WHERE id IN ({selected}) ORDER BY created_at,rowid LIMIT 1)),
            EXISTS(SELECT 1 FROM messages b WHERE b.conversation_id=?1 AND (b.created_at,b.rowid)>(SELECT created_at,rowid FROM messages WHERE id IN ({selected}) ORDER BY created_at DESC,rowid DESC LIMIT 1))")
    } else {
        "0,0".into()
    };
    let mut stmt = c.prepare(&format!(
        "SELECT {MESSAGE_COLUMNS},{boundaries} FROM messages WHERE id IN ({selected}) ORDER BY created_at,rowid"
    ))?;
    let mut has_more_before = false;
    let mut has_more_after = false;
    let mut rows = stmt.query(bindings)?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next()? {
        has_more_before = row.get(24)?;
        has_more_after = row.get(25)?;
        messages.push(message_row(row)?);
    }
    let mut page = MessagePage {
        before_cursor: messages.first().map(|m| m.id.clone()),
        after_cursor: messages.last().map(|m| m.id.clone()),
        messages: Vec::new(),
        has_more_before,
        has_more_after,
        history_input: Vec::new(),
    };
    if messages.is_empty() {
        return Ok(page);
    }
    let indices: HashMap<String, usize> = messages
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id.clone(), i))
        .collect();
    let requirements = if window {
        format!(" UNION ALL SELECT {},NULL,0 FROM attachments a WHERE a.id IN (
            SELECT MIN(a.id) FROM attachments a JOIN message_attachments ma ON ma.attachment_id=a.id
            JOIN messages m ON m.id=ma.message_id WHERE m.conversation_id=?1 AND (m.role='user' OR m.status='complete') GROUP BY a.kind)", crate::attachments::COLUMNS)
    } else {
        String::new()
    };
    let mut stmt = c.prepare(&format!("SELECT {},ma.message_id,ma.position FROM attachments a JOIN message_attachments ma ON ma.attachment_id=a.id WHERE ma.message_id IN ({selected}){requirements} ORDER BY 10,11", crate::attachments::COLUMNS))?;
    for row in stmt.query_map(bindings, |r| {
        Ok((r.get::<_, Option<String>>(9)?, crate::attachments::row(r)?))
    })? {
        let (key, attachment) = row?;
        if let Some(key) = key {
            messages[indices[&key]].attachments.push(attachment);
        } else {
            page.history_input.push(HistoryInput {
                kind: attachment.kind,
                original_name: attachment.original_name,
            });
        }
    }
    let mut stmt = c.prepare(&format!(
        "SELECT {WEB_COLUMNS},message_id FROM message_web WHERE message_id IN ({selected})"
    ))?;
    for row in stmt.query_map(bindings, |r| Ok((r.get::<_, String>(11)?, web_row(r)?)))? {
        let (key, web) = row?;
        messages[indices[&key]].web = Some(web);
    }
    let mut stmt = c.prepare(&format!("SELECT id,url,title,position,cited,message_id FROM message_web_sources WHERE message_id IN ({selected}) ORDER BY message_id,position"))?;
    for row in stmt.query_map(bindings, |r| {
        Ok((
            r.get::<_, String>(5)?,
            WebSource {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                position: r.get(3)?,
                cited: r.get(4)?,
            },
        ))
    })? {
        let (key, source) = row?;
        if let Some(web) = &mut messages[indices[&key]].web {
            web.sources.push(source);
        }
    }
    let mut stmt = c.prepare(&format!("SELECT source_id,start_index,end_index,position,index_unit,message_id FROM message_citations WHERE message_id IN ({selected}) ORDER BY message_id,position"))?;
    for row in stmt.query_map(bindings, |r| {
        Ok((
            r.get::<_, String>(5)?,
            Citation {
                source_id: r.get(0)?,
                start_index: r.get(1)?,
                end_index: r.get(2)?,
                position: r.get(3)?,
                index_unit: r.get(4)?,
            },
        ))
    })? {
        let (key, citation) = row?;
        if let Some(web) = &mut messages[indices[&key]].web {
            web.citations.push(citation);
        }
    }
    let mut stmt = c.prepare(&format!("SELECT provider_id,action,engine,query,url,tool_call_id,sequence,message_id FROM web_activity WHERE message_id IN ({selected}) ORDER BY message_id,sequence"))?;
    for row in stmt.query_map(bindings, |r| {
        Ok((
            r.get::<_, String>(7)?,
            WebActivity {
                provider_id: r.get(0)?,
                action: r.get(1)?,
                engine: r.get(2)?,
                query: r.get(3)?,
                url: r.get(4)?,
                tool_call_id: r.get(5)?,
                sequence: r.get(6)?,
            },
        ))
    })? {
        let (key, activity) = row?;
        if let Some(web) = &mut messages[indices[&key]].web {
            web.activity.push(activity);
        }
    }
    page.messages = messages;
    Ok(page)
}

fn load_messages(c: &Connection, scope: &str, id: &str) -> rusqlite::Result<Vec<Message>> {
    Ok(load_selection(
        c,
        &format!("SELECT id FROM messages WHERE {scope}=?1"),
        &[&id],
        false,
    )?
    .messages)
}

/// Cursors carry identity, not a cached rowid: SQLite may renumber unaliased
/// rowids during VACUUM. Resolve the identity inside the same locked read and
/// compare the canonical (created_at,rowid) tuple, including branch copies.
pub fn message_page(
    db: &Db,
    conversation_id: &str,
    input: MessagePageInput,
) -> AppResult<MessagePage> {
    if [&input.before, &input.after, &input.around]
        .iter()
        .filter(|v| v.is_some())
        .count()
        > 1
    {
        return Err("Choose one history cursor or target".into());
    }
    let limit = input.limit.unwrap_or(120).clamp(1, 150);
    let anchor = input
        .before
        .as_ref()
        .or(input.after.as_ref())
        .or(input.around.as_ref());
    let key = "(SELECT created_at,rowid FROM messages WHERE conversation_id=?1 AND id=?2)";
    let selected = if input.around.is_some() {
        format!("SELECT id FROM (SELECT id FROM messages WHERE conversation_id=?1 AND (created_at,rowid)<{key} ORDER BY created_at DESC,rowid DESC LIMIT (?3-1)/2)
            UNION ALL SELECT id FROM messages WHERE conversation_id=?1 AND id=?2
            UNION ALL SELECT id FROM (SELECT id FROM messages WHERE conversation_id=?1 AND (created_at,rowid)>{key} ORDER BY created_at,rowid LIMIT ?3-1-(?3-1)/2)")
    } else if input.after.is_some() {
        format!("SELECT id FROM messages WHERE conversation_id=?1 AND (created_at,rowid)>{key} ORDER BY created_at,rowid LIMIT ?3")
    } else {
        let condition = if input.before.is_some() {
            format!("AND (created_at,rowid)<{key}")
        } else {
            "AND (?2 IS NULL)".into()
        };
        format!("SELECT id FROM messages WHERE conversation_id=?1 {condition} ORDER BY created_at DESC,rowid DESC LIMIT ?3")
    };
    let page = with_db(db, |c| {
        load_selection(c, &selected, &[&conversation_id, &anchor, &limit], true)
    })?;
    if page.messages.is_empty() && input.around.is_some() {
        return Err("The matching message no longer exists in this conversation".into());
    }
    Ok(page)
}

pub fn list_messages(db: &Db, conversation_id: &str) -> AppResult<Vec<Message>> {
    with_db(db, |c| load_messages(c, "conversation_id", conversation_id))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationResult {
    pub message: Message,
    pub conversation: Conversation,
}

/// Read only the completed turn and its sidebar record, under one DB lock.
pub fn generation_result(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
) -> AppResult<GenerationResult> {
    with_db(db, |c| {
        let message = load_messages(c, "id", message_id)?
            .into_iter()
            .next()
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        if message.conversation_id != conversation_id {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        let conversation = c.query_row(
            &format!("SELECT {CONVERSATION_COLUMNS} FROM conversations WHERE id=?1"),
            [conversation_id],
            conversation_row,
        )?;
        Ok(GenerationResult {
            message,
            conversation,
        })
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub conversation_id: String,
    pub message_id: Option<String>,
    pub title: String,
    pub snippet: String,
    pub category: String,
    pub created_at: String,
}

/// All terms must match; the last characters of each term may be incomplete.
/// User text is quoted, never interpreted as FTS operators or SQL.
pub fn search_conversations(
    db: &Db,
    query: &str,
    archived: bool,
    limit: u32,
    offset: u32,
) -> AppResult<Vec<SearchResult>> {
    let query = query.chars().take(256).collect::<String>();
    let query = query.trim();
    let literal = query
        .chars()
        .any(|c| !c.is_alphanumeric() && !c.is_whitespace());
    let terms: Vec<_> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .take(12)
        .map(|s| format!("\"{s}\"*"))
        .collect();
    if terms.is_empty() && !literal {
        return Ok(Vec::new());
    }
    let expression = terms.join(" AND ");
    with_db(db, |c| {
        let mut results = Vec::new();
        // unicode61 remains the primary index. A literal pass also handles two
        // character terms such as C#, which a trigram index cannot retrieve.
        // Results and pagination are bounded to the sidebar's 200-result cap.
        if literal {
            let pattern = format!(
                "%{}%",
                query
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            let mut stmt = c.prepare("SELECT d.conversation_id,d.message_id,c.title,d.text,d.category,COALESCE(m.created_at,c.updated_at)
                FROM search_documents d JOIN conversations c ON c.id=d.conversation_id LEFT JOIN messages m ON m.id=d.message_id
                WHERE d.text LIKE ?1 ESCAPE '\\' AND c.archived=?2 ORDER BY c.updated_at DESC,d.id LIMIT 200")?;
            results = stmt
                .query_map(params![pattern, archived], |r| {
                    let mut result = search_result_row(r)?;
                    result.snippet = literal_snippet(&result.snippet, query);
                    Ok(result)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        if !terms.is_empty() {
            let mut stmt = c.prepare("SELECT d.conversation_id,d.message_id,c.title,snippet(conversation_fts,0,'','','…',28),d.category,COALESCE(m.created_at,c.updated_at)
            FROM conversation_fts JOIN search_documents d ON d.id=conversation_fts.rowid
            JOIN conversations c ON c.id=d.conversation_id LEFT JOIN messages m ON m.id=d.message_id
            WHERE conversation_fts MATCH ?1 AND c.archived=?2
            ORDER BY bm25(conversation_fts),c.updated_at DESC,d.id LIMIT 200")?;
            let rows = stmt
                .query_map(params![expression, archived], search_result_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            results.extend(rows);
        }
        let mut seen = std::collections::HashSet::new();
        Ok(results
            .into_iter()
            .filter(|r| seen.insert((r.conversation_id.clone(), r.message_id.clone())))
            .take(200)
            .skip(offset.min(200) as usize)
            .take(limit.clamp(1, 200) as usize)
            .collect())
    })
}

fn search_result_row(r: &Row<'_>) -> rusqlite::Result<SearchResult> {
    Ok(SearchResult {
        conversation_id: r.get(0)?,
        message_id: r.get(1)?,
        title: r.get(2)?,
        snippet: r.get(3)?,
        category: r.get(4)?,
        created_at: r.get(5)?,
    })
}

/// Centre plain text on the literal match; slice by characters, never UTF-8 bytes.
fn literal_snippet(text: &str, query: &str) -> String {
    let position = text
        .to_ascii_lowercase()
        .find(&query.to_ascii_lowercase())
        .unwrap_or(0);
    let before = text[..position].chars().count();
    let start = before.saturating_sub(60);
    let length = (query.chars().count() + 120).min(256);
    let excerpt: String = text.chars().skip(start).take(length).collect();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        excerpt,
        if start + length < text.chars().count() {
            "…"
        } else {
            ""
        }
    )
}

pub fn insert_message(
    db: &Db,
    conversation_id: &str,
    role: &str,
    content: &str,
    status: &str,
    provider_id: Option<&str>,
    model_id: Option<&str>,
) -> AppResult<Message> {
    let id = new_id();
    let time = now();
    with_db(db, |c| {
        c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)", params![id,conversation_id,role,content,status,time,provider_id,model_id])?;
        c.execute(
            "UPDATE conversations SET updated_at=?2 WHERE id=?1",
            params![conversation_id, time],
        )?;
        c.query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id=?1"),
            [&id],
            message_row,
        )
    })
}

pub struct MessageOutcome<'a> {
    pub content: &'a str,
    pub status: &'a str,
    pub model: Option<&'a str>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub cost_usd: Option<f64>,
    pub request_id: Option<&'a str>,
    pub error: Option<&'a str>,
    pub provider_state: Option<&'a str>,
    pub accounting: Option<&'a crate::cost::Accounting>,
    pub web: Option<&'a crate::web::WebResult>,
}

/// Replace only the bounded web provenance belonging to this message. The
/// caller supplies a transaction shared with final text and request accounting.
fn save_message_web(
    connection: &Connection,
    message_id: &str,
    web: &crate::web::WebResult,
) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM message_web WHERE message_id=?1", [message_id])?;
    connection.execute(
        "INSERT INTO message_web(message_id,enabled,used,search_calls,fetch_calls,warning,reported_cost_usd,estimated_cost_usd,cost_source,included_in_reported_total,unknown_cost,pricing_snapshot)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![message_id,web.enabled,web.used,web.search_calls,web.fetch_calls,web.warning,
            web.cost.reported_cost_usd,web.cost.estimated_cost_usd,web.cost.cost_source,
            web.cost.included_in_reported_total,web.cost.unknown,
            web.cost.pricing_snapshot.as_ref().map(ToString::to_string)],
    )?;
    for source in &web.sources {
        connection.execute(
            "INSERT INTO message_web_sources(message_id,id,url,title,position,cited) VALUES (?1,?2,?3,?4,?5,?6)",
            params![message_id,source.id,source.url,source.title,source.position,source.cited],
        )?;
    }
    for citation in &web.citations {
        connection.execute(
            "INSERT INTO message_citations(message_id,source_id,start_index,end_index,position,index_unit) VALUES (?1,?2,?3,?4,?5,?6)",
            params![message_id,citation.source_id,citation.start_index,citation.end_index,citation.position,citation.index_unit],
        )?;
    }
    for activity in &web.activity {
        connection.execute(
            "INSERT INTO web_activity(message_id,provider_id,action,engine,query,url,tool_call_id,sequence) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
            params![message_id,activity.provider_id,activity.action,activity.engine,activity.query,activity.url,activity.tool_call_id,activity.sequence],
        )?;
    }
    Ok(())
}

const WEB_COLUMNS: &str = "enabled,used,search_calls,fetch_calls,warning,reported_cost_usd,estimated_cost_usd,cost_source,included_in_reported_total,unknown_cost,pricing_snapshot";
fn web_row(row: &Row<'_>) -> rusqlite::Result<crate::web::WebResult> {
    use crate::web::{WebCost, WebResult};
    Ok(WebResult {
        enabled: row.get(0)?,
        used: row.get(1)?,
        search_calls: row.get(2)?,
        fetch_calls: row.get(3)?,
        warning: row.get(4)?,
        cost: WebCost {
            reported_cost_usd: row.get(5)?,
            estimated_cost_usd: row.get(6)?,
            cost_source: row.get(7)?,
            included_in_reported_total: row.get(8)?,
            unknown: row.get(9)?,
            pricing_snapshot: row
                .get::<_, Option<String>>(10)?
                .and_then(|v| serde_json::from_str(&v).ok()),
        },
        ..WebResult::default()
    })
}

#[cfg(test)]
fn message_web(
    connection: &Connection,
    message_id: &str,
) -> rusqlite::Result<Option<crate::web::WebResult>> {
    use crate::web::{Citation, WebActivity, WebSource};
    let Some(mut web) = connection
        .query_row(
            &format!("SELECT {WEB_COLUMNS} FROM message_web WHERE message_id=?1"),
            [message_id],
            web_row,
        )
        .optional()?
    else {
        return Ok(None);
    };
    web.sources = connection
        .prepare("SELECT id,url,title,position,cited FROM message_web_sources WHERE message_id=?1 ORDER BY position")?
        .query_map([message_id], |row| {
            Ok(WebSource {
                id: row.get(0)?,
                url: row.get(1)?,
                title: row.get(2)?,
                position: row.get(3)?,
                cited: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    web.citations = connection
        .prepare("SELECT source_id,start_index,end_index,position,index_unit FROM message_citations WHERE message_id=?1 ORDER BY position")?
        .query_map([message_id], |row| {
            Ok(Citation {
                source_id: row.get(0)?,
                start_index: row.get(1)?,
                end_index: row.get(2)?,
                position: row.get(3)?,
                index_unit: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    web.activity = connection
        .prepare("SELECT provider_id,action,engine,query,url,tool_call_id,sequence FROM web_activity WHERE message_id=?1 ORDER BY sequence")?
        .query_map([message_id], |row| {
            Ok(WebActivity {
                provider_id: row.get(0)?,
                action: row.get(1)?,
                engine: row.get(2)?,
                query: row.get(3)?,
                url: row.get(4)?,
                tool_call_id: row.get(5)?,
                sequence: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(web))
}

pub fn finish_message(db: &Db, id: &str, outcome: MessageOutcome<'_>) -> AppResult<()> {
    let accounting = outcome.accounting;
    let pricing_snapshot =
        accounting.and_then(|a| a.pricing_snapshot.as_ref().map(ToString::to_string));
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let updated = tx.execute("UPDATE messages SET content=?2,status=?3,model_id=COALESCE(?4,model_id),prompt_tokens=?5,completion_tokens=?6,reasoning_tokens=?7,cost_usd=?8,request_id=?9,error=?10,provider_state=?11,cached_input_tokens=?12,cache_write_input_tokens=?13,total_tokens=?14,service_tier=?15,reported_cost_usd=?16,estimated_cost_usd=?17,cost_source=?18,pricing_snapshot=?19 WHERE id=?1",
        params![id,outcome.content,outcome.status,outcome.model,outcome.prompt_tokens,outcome.completion_tokens,outcome.reasoning_tokens,outcome.cost_usd,outcome.request_id,outcome.error,outcome.provider_state,
            accounting.and_then(|a| a.cached_input_tokens),accounting.and_then(|a| a.cache_write_input_tokens),accounting.and_then(|a| a.total_tokens),
            accounting.and_then(|a| a.service_tier.as_deref()),accounting.and_then(|a| a.reported_cost_usd),accounting.and_then(|a| a.estimated_cost_usd),
            accounting.and_then(|a| a.cost_source.as_deref()),pricing_snapshot]).map_err(|e| e.to_string())?;
    if updated != 1 {
        return Err("Assistant message no longer exists".into());
    }
    if let Some(web) = outcome.web {
        save_message_web(&tx, id, web).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

pub fn setting(db: &Db, key: &str) -> AppResult<Option<String>> {
    with_db(db, |c| {
        c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()
    })
}

pub fn set_setting(db: &Db, key: &str, value: &str) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key,value])?;
        Ok(())
    })
}

/// Invalid or missing persisted preferences fall back to the conservative
/// defaults; saving still rejects unsupported values explicitly.
pub fn web_settings(db: &Db) -> AppResult<crate::web::WebSettings> {
    let mut settings = crate::web::WebSettings::default();
    if let Some(engine) = setting(db, "openrouter_search_engine")? {
        let candidate = crate::web::WebSettings {
            openrouter_search_engine: engine,
            ..settings.clone()
        };
        if candidate.validate().is_ok() {
            settings.openrouter_search_engine = candidate.openrouter_search_engine;
        }
    }
    if let Some(max_tool_calls) = setting(db, "max_web_tool_calls")?.and_then(|s| s.parse().ok()) {
        let candidate = crate::web::WebSettings {
            max_tool_calls,
            ..settings.clone()
        };
        if candidate.validate().is_ok() {
            settings.max_tool_calls = max_tool_calls;
        }
    }
    Ok(settings)
}

pub fn save_web_settings(db: &Db, settings: &crate::web::WebSettings) -> AppResult<()> {
    settings.validate()?;
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    for (key, value) in [
        (
            "openrouter_search_engine",
            settings.openrouter_search_engine.clone(),
        ),
        ("max_web_tool_calls", settings.max_tool_calls.to_string()),
    ] {
        tx.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key,value]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub reasoning_tokens: i64,
    pub cached_input_tokens: i64,
    pub cache_write_input_tokens: i64,
    pub cost_usd: f64,
    pub reported_cost_usd: f64,
    pub estimated_cost_usd: f64,
    pub unknown_cost_count: i64,
    pub web_search_count: i64,
    pub web_response_count: i64,
    pub web_enabled_response_count: i64,
    pub reported_web_cost_usd: f64,
    pub estimated_web_cost_usd: f64,
    pub unknown_web_cost_count: i64,
    pub inseparable_web_cost_count: i64,
    pub by_model: Vec<ModelUsage>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUsage {
    pub provider_id: String,
    pub model_id: String,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub cached_input_tokens: i64,
    pub cache_write_input_tokens: i64,
    pub cost_usd: f64,
    pub reported_cost_usd: f64,
    pub estimated_cost_usd: f64,
    pub unknown_cost_count: i64,
    pub web_search_count: i64,
    pub web_response_count: i64,
    pub web_enabled_response_count: i64,
    pub reported_web_cost_usd: f64,
    pub estimated_web_cost_usd: f64,
    pub unknown_web_cost_count: i64,
    pub inseparable_web_cost_count: i64,
}

/// Calendar scopes require explicit instants from the UI's local calendar.
/// UTC storage and the backend's own timezone do not determine those periods.
pub fn usage(
    db: &Db,
    scope: &str,
    conversation_id: Option<&str>,
    since: Option<&str>,
    until: Option<&str>,
) -> AppResult<UsageSummary> {
    match scope {
        "day" | "month" => {
            let start = since.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
            let end = until.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
            if !matches!((start, end), (Some(start), Some(end)) if start <= end) {
                return Err("Calendar usage requires valid start and end instants".into());
            }
        }
        "conversation" if conversation_id.is_some() => {}
        "conversation" => return Err("Conversation usage requires a conversation ID".into()),
        _ => return Err("Unknown usage scope".into()),
    }
    with_db(db, |c| {
        // Cache buckets are input breakdowns; reasoning is included in output.
        // julianday compares instants across RFC 3339 offset/precision spellings.
        // The message amounts already include accounted web charges. Web cost
        // columns are a disclosure of that total, never an additional charge.
        // Interrupted hosted-tool requests may have incurred costs, so preserve
        // their returned amounts and explicit uncertainty without treating them
        // as completed answers or inferring unobserved search activity.
        let mut stmt = c.prepare(
            "SELECT COALESCE(m.provider_id,'openrouter'), COALESCE(model_id,'Unknown'),
                COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0),
                COALESCE(SUM(reasoning_tokens),0),
                COALESCE(SUM(CASE WHEN m.cost_source IS NOT NULL THEN m.reported_cost_usd END),0),
                COALESCE(SUM(CASE WHEN m.cost_source IS NOT NULL THEN m.estimated_cost_usd END),0),
                SUM(CASE WHEN m.cost_source IS NULL OR ((w.enabled=1 OR w.used=1) AND w.unknown_cost=1 AND w.included_in_reported_total=0) THEN 1 ELSE 0 END),
                COALESCE(SUM(cached_input_tokens),0), COALESCE(SUM(cache_write_input_tokens),0),
                COALESCE(SUM(w.search_calls),0),
                COALESCE(SUM(w.used),0), COALESCE(SUM(w.enabled),0),
                COALESCE(SUM(w.reported_cost_usd),0), COALESCE(SUM(w.estimated_cost_usd),0),
                COALESCE(SUM(CASE WHEN (w.enabled=1 OR w.used=1) AND w.unknown_cost=1 THEN 1 ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN (w.enabled=1 OR w.used=1) AND w.unknown_cost=1 AND w.included_in_reported_total=1 THEN 1 ELSE 0 END),0)
            FROM messages m LEFT JOIN message_web w ON w.message_id=m.id
            WHERE role='assistant' AND history_copy=0
                AND (status='complete' OR w.used=1 OR (w.enabled=1 AND w.unknown_cost=1) OR (w.message_id IS NOT NULL AND m.cost_source IS NOT NULL))
                AND (?1 != 'conversation' OR conversation_id=?2)
                AND (?1 = 'conversation' OR (julianday(created_at)>=julianday(?3)
                    AND julianday(created_at)<=julianday(?4)))
            GROUP BY COALESCE(m.provider_id,'openrouter'),COALESCE(model_id,'Unknown')",
        )?;
        let rows = stmt.query_map(params![scope, conversation_id, since, until], |r| {
            let reported: f64 = r.get(5)?;
            let estimated: f64 = r.get(6)?;
            Ok((
                ModelUsage {
                    provider_id: r.get(0)?,
                    model_id: r.get(1)?,
                    prompt_tokens: r.get(2)?,
                    completion_tokens: r.get(3)?,
                    cached_input_tokens: r.get(8)?,
                    cache_write_input_tokens: r.get(9)?,
                    cost_usd: reported + estimated,
                    reported_cost_usd: reported,
                    estimated_cost_usd: estimated,
                    unknown_cost_count: r.get(7)?,
                    web_search_count: r.get(10)?,
                    web_response_count: r.get(11)?,
                    web_enabled_response_count: r.get(12)?,
                    reported_web_cost_usd: r.get(13)?,
                    estimated_web_cost_usd: r.get(14)?,
                    unknown_web_cost_count: r.get(15)?,
                    inseparable_web_cost_count: r.get(16)?,
                },
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut summary = UsageSummary {
            prompt_tokens: 0,
            completion_tokens: 0,
            reasoning_tokens: 0,
            cached_input_tokens: 0,
            cache_write_input_tokens: 0,
            cost_usd: 0.0,
            reported_cost_usd: 0.0,
            estimated_cost_usd: 0.0,
            unknown_cost_count: 0,
            web_search_count: 0,
            web_response_count: 0,
            web_enabled_response_count: 0,
            reported_web_cost_usd: 0.0,
            estimated_web_cost_usd: 0.0,
            unknown_web_cost_count: 0,
            inseparable_web_cost_count: 0,
            by_model: vec![],
        };
        for row in rows {
            let (item, reasoning) = row?;
            summary.prompt_tokens += item.prompt_tokens;
            summary.completion_tokens += item.completion_tokens;
            summary.reasoning_tokens += reasoning;
            summary.cached_input_tokens += item.cached_input_tokens;
            summary.cache_write_input_tokens += item.cache_write_input_tokens;
            summary.reported_cost_usd += item.reported_cost_usd;
            summary.estimated_cost_usd += item.estimated_cost_usd;
            summary.unknown_cost_count += item.unknown_cost_count;
            summary.web_search_count += item.web_search_count;
            summary.web_response_count += item.web_response_count;
            summary.web_enabled_response_count += item.web_enabled_response_count;
            summary.reported_web_cost_usd += item.reported_web_cost_usd;
            summary.estimated_web_cost_usd += item.estimated_web_cost_usd;
            summary.unknown_web_cost_count += item.unknown_web_cost_count;
            summary.inseparable_web_cost_count += item.inseparable_web_cost_count;
            summary.by_model.push(item);
        }
        summary.cost_usd = summary.reported_cost_usd + summary.estimated_cost_usd;
        summary
            .by_model
            .sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd));
        Ok(summary)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn v07_migration_populates_search_without_rewriting_history() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-v07-search-{}.sqlite3", new_id()));
        {
            let c = Connection::open(&path).unwrap();
            for migration in [
                include_str!("../migrations/001_initial.sql"),
                include_str!("../migrations/002_model_reasoning.sql"),
                include_str!("../migrations/003_providers.sql"),
                include_str!("../migrations/004_preserve_assistant_chats.sql"),
                include_str!("../migrations/005_model_intelligence.sql"),
                include_str!("../migrations/006_attachments_and_branches.sql"),
                include_str!("../migrations/007_web_access.sql"),
            ] {
                c.execute_batch(migration).unwrap();
            }
            c.execute_batch("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Archived research','openrouter','m','2026-10-07','2026-10-07');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES ('m','c','user','Immutable pre-migration text','complete','2026-10-07');
                INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES ('f','prior-notes.md','text/markdown','text','f',0,'hash','2026-10-07');
                INSERT INTO message_attachments VALUES ('m','f',0);").unwrap();
        }
        {
            let database = open(&path).unwrap();
            assert_eq!(
                list_messages(&database, "c").unwrap()[0].content,
                "Immutable pre-migration text"
            );
            assert_eq!(
                search_conversations(&database, "immutable", false, 50, 0).unwrap()[0]
                    .message_id
                    .as_deref(),
                Some("m")
            );
            assert_eq!(
                search_conversations(&database, "prior notes", false, 50, 0).unwrap()[0].category,
                "attachment"
            );
            assert_eq!(
                search_conversations(&database, "research", false, 50, 0).unwrap()[0].category,
                "metadata"
            );
            with_db(&database, |c| {
                c.execute("UPDATE conversations SET archived=1 WHERE id='c'", [])?;
                Ok(())
            })
            .unwrap();
            assert!(search_conversations(&database, "immutable", false, 50, 0)
                .unwrap()
                .is_empty());
            assert_eq!(
                search_conversations(&database, "immutable", true, 50, 0)
                    .unwrap()
                    .len(),
                1
            );
            with_db(&database, |c| {
                c.execute("DELETE FROM messages WHERE id='m'", [])?;
                Ok(())
            })
            .unwrap();
            assert!(search_conversations(&database, "immutable", true, 50, 0)
                .unwrap()
                .is_empty());
        }
        std::fs::remove_file(path).unwrap();
    }

    fn memory_database() -> Db {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
        for migration in [
            include_str!("../migrations/001_initial.sql"),
            include_str!("../migrations/002_model_reasoning.sql"),
            include_str!("../migrations/003_providers.sql"),
            include_str!("../migrations/004_preserve_assistant_chats.sql"),
            include_str!("../migrations/005_model_intelligence.sql"),
            include_str!("../migrations/006_attachments_and_branches.sql"),
            include_str!("../migrations/007_web_access.sql"),
            include_str!("../migrations/008_search.sql"),
        ] {
            connection.execute_batch(migration).unwrap();
        }
        Mutex::new(connection)
    }
    fn fixture_chat(db: &Db) -> Conversation {
        start_chat(
            db,
            StartChatInput {
                assistant_id: None,
                folder_id: None,
                provider_id: "openrouter".into(),
                model_id: "fixture".into(),
                generation_settings: json!({}),
                web_mode: "off".into(),
            },
            "Initial message",
        )
        .unwrap()
        .conversation
    }
    #[test]
    fn batched_hydration_matches_legacy_and_has_constant_select_count() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SELECTS: AtomicUsize = AtomicUsize::new(0);
        fn count(event: rusqlite::trace::TraceEvent<'_>) {
            if matches!(event, rusqlite::trace::TraceEvent::Stmt(_, sql) if sql.trim_start().starts_with("SELECT"))
            {
                SELECTS.fetch_add(1, Ordering::SeqCst);
            }
        }
        for size in [20, 200, 1000] {
            let database = memory_database();
            let chat = fixture_chat(&database);
            with_db(&database, |c| {
                c.execute("DELETE FROM messages WHERE conversation_id=?1",[&chat.id])?;
                for id in ["first","second"] { c.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at,staged) VALUES (?1,?1,'text/plain','text',?1,4,'hash','2026-10-07',0)",[id])?; }
                for index in 0..size {
                    let id=format!("m-{index}");
                    c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,history_copy,provider_state) VALUES (?1,?2,?3,?4,'complete','2026-10-07T12:00:00Z',?5,'[]')",params![id,chat.id,if index%2==0 {"user"} else {"assistant"},format!("Turn {index}: ```python\nprint('fixture')\n```"),index%5==0])?;
                    // Insert backwards to distinguish relation order from insertion order.
                    c.execute("INSERT INTO message_attachments VALUES (?1,'second',1), (?1,'first',0)",[&id])?;
                    if index%2==1 { save_message_web(c,&id,&web_fixture("openrouter"))?; }
                }
                Ok(())
            }).unwrap();
            database.lock().unwrap().trace_v2(
                rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
                Some(count),
            );
            SELECTS.store(0, Ordering::SeqCst);
            let start = std::time::Instant::now();
            let batched = list_messages(&database, &chat.id).unwrap();
            let batch_time = start.elapsed();
            assert_eq!(SELECTS.load(Ordering::SeqCst), 6);
            SELECTS.store(0, Ordering::SeqCst);
            let start = std::time::Instant::now();
            let legacy=with_db(&database, |c| {
                let mut stmt=c.prepare(&format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id=?1 ORDER BY created_at,rowid"))?;
                let mut rows=stmt.query_map([&chat.id],message_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
                for row in &mut rows { row.attachments=crate::attachments::message_attachments(c,&row.id)?;row.web=message_web(c,&row.id)?; }
                Ok(rows)
            }).unwrap();
            let legacy_time = start.elapsed();
            let old_count = SELECTS.load(Ordering::SeqCst);
            assert_eq!(old_count, 1 + 2 * size + 3 * (size / 2));
            assert_eq!(
                serde_json::to_value(&batched).unwrap(),
                serde_json::to_value(&legacy).unwrap()
            );
            assert_eq!(batched[0].attachments[0].id, "first");
            assert_eq!(batched.last().unwrap().id, format!("m-{}", size - 1));
            assert_eq!(batched[1].web.as_ref().unwrap().citations[0].position, 0);
            assert_eq!(batched[1].provider_state, legacy[1].provider_state);
            eprintln!("hydration {size} messages: {old_count} -> 6 SELECTs; legacy {legacy_time:?}; batched {batch_time:?}");
            database
                .lock()
                .unwrap()
                .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
            let result = generation_result(&database, &chat.id, &batched[1].id).unwrap();
            assert_eq!(
                serde_json::to_value(result.message).unwrap(),
                serde_json::to_value(&batched[1]).unwrap()
            );
            assert!(generation_result(&database, "other", &batched[1].id).is_err());
            database.lock().unwrap().trace_v2(
                rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
                Some(count),
            );
            SELECTS.store(0, Ordering::SeqCst);
            let start = std::time::Instant::now();
            let mut page = message_page(&database, &chat.id, MessagePageInput::default()).unwrap();
            let page_time = start.elapsed();
            assert_eq!(SELECTS.load(Ordering::SeqCst), 6);
            assert_eq!(page.messages.len(), size.min(120));
            assert!(!page.has_more_after);
            assert_eq!(page.has_more_before, size > 120);
            assert_eq!(page.history_input.len(), 1);
            let mut restored = page.messages.clone();
            while page.has_more_before {
                SELECTS.store(0, Ordering::SeqCst);
                page = message_page(
                    &database,
                    &chat.id,
                    MessagePageInput {
                        before: page.before_cursor,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(SELECTS.load(Ordering::SeqCst), 6);
                assert!(page.has_more_after);
                let mut previous = page.messages.clone();
                previous.extend(restored);
                restored = previous;
            }
            assert_eq!(
                serde_json::to_value(&restored).unwrap(),
                serde_json::to_value(&batched).unwrap()
            );
            assert_eq!(
                restored
                    .iter()
                    .map(|m| &m.id)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                size
            );
            eprintln!(
                "latest page {size} messages: {} mounted; 6 SELECTs; {page_time:?}",
                size.min(120)
            );
            if size == 1000 {
                SELECTS.store(0, Ordering::SeqCst);
                let start = std::time::Instant::now();
                let target = message_page(
                    &database,
                    &chat.id,
                    MessagePageInput {
                        around: Some("m-700".into()),
                        ..Default::default()
                    },
                )
                .unwrap();
                eprintln!(
                    "target m-700: {:?}; {} messages",
                    start.elapsed(),
                    target.messages.len()
                );
                assert_eq!(SELECTS.load(Ordering::SeqCst), 6);
                assert_eq!(target.messages.len(), 120);
                assert_eq!(target.messages[59].id, "m-700");
                assert_eq!(target.messages[0].id, "m-641");
                assert_eq!(target.messages.last().unwrap().id, "m-760");
                assert!(target.has_more_before && target.has_more_after);
                let newer = message_page(
                    &database,
                    &chat.id,
                    MessagePageInput {
                        after: target.after_cursor,
                        ..Default::default()
                    },
                )
                .unwrap();
                assert_eq!(newer.messages[0].id, "m-761");
                assert_eq!(newer.messages.last().unwrap().id, "m-880");
                database
                    .lock()
                    .unwrap()
                    .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
                let branch = branch_conversation(&database, &chat.id, "m-700").unwrap();
                let copied = list_messages(&database, &branch.id).unwrap();
                assert_eq!(copied.len(), 701);
                let copied_page =
                    message_page(&database, &branch.id, MessagePageInput::default()).unwrap();
                assert_eq!(copied_page.messages.len(), 120);
                assert!(copied_page
                    .messages
                    .iter()
                    .all(|m| m.history_copy && m.attachments.len() == 2));
                assert_eq!(
                    copied_page.messages.last().unwrap().content,
                    batched[700].content
                );
                assert!(copied_page
                    .messages
                    .iter()
                    .any(|m| m.web.as_ref().is_some_and(|w| !w.citations.is_empty())));
            }
            database
                .lock()
                .unwrap()
                .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
        }
    }
    #[test]
    fn message_page_bounds_and_cursor_scope_are_validated() {
        let database = memory_database();
        let chat = fixture_chat(&database);
        let other = fixture_chat(&database);
        assert!(message_page(
            &database,
            &chat.id,
            MessagePageInput {
                before: Some("a".into()),
                after: Some("b".into()),
                ..Default::default()
            }
        )
        .is_err());
        let target = list_messages(&database, &other.id).unwrap()[0].id.clone();
        assert!(message_page(
            &database,
            &chat.id,
            MessagePageInput {
                around: Some(target),
                ..Default::default()
            }
        )
        .is_err());
        assert_eq!(
            message_page(
                &database,
                &chat.id,
                MessagePageInput {
                    limit: Some(0),
                    ..Default::default()
                }
            )
            .unwrap()
            .messages
            .len(),
            1
        );
        assert!(
            message_page(&database, "missing", MessagePageInput::default())
                .unwrap()
                .messages
                .is_empty()
        );
    }

    #[test]
    fn technical_search_preserves_literal_punctuation_and_escapes_wildcards() {
        let database = memory_database();
        let chat = fixture_chat(&database);
        with_db(&database, |c| {
            // Probe the actual bundled tokenizer, rather than inferring support
            // from a system sqlite3 binary. Two-character C# still needs fallback.
            let trigram = c
                .execute_batch(
                    "CREATE VIRTUAL TABLE temp.trigram_probe USING fts5(text,tokenize='trigram');
                INSERT INTO trigram_probe(text) VALUES ('C++ C#');",
                )
                .is_ok();
            eprintln!(
                "bundled SQLite {}: trigram available={trigram}",
                rusqlite::version()
            );
            if trigram {
                let count: i64 = c.query_row(
                    "SELECT count(*) FROM trigram_probe WHERE trigram_probe MATCH '\"C#\"'",
                    [],
                    |r| r.get(0),
                )?;
                assert_eq!(count, 0);
            }
            Ok(())
        })
        .unwrap();
        for query in [
            "C++",
            "C#",
            "std::vector",
            "foo.bar()",
            "/api/v1/models",
            "p-value",
            "x[:, 1]",
            r"100%_\literal",
        ] {
            let content = format!(
                "{} exact {query} here {}",
                "prefix ".repeat(40),
                "suffix ".repeat(40)
            );
            let message = insert_message(
                &database, &chat.id, "user", &content, "complete", None, None,
            )
            .unwrap();
            let results = search_conversations(&database, query, false, 200, 0).unwrap();
            let hits: Vec<_> = results
                .iter()
                .filter(|r| r.message_id.as_deref() == Some(&message.id))
                .collect();
            assert_eq!(hits.len(), 1, "{query}");
            assert!(
                hits[0].snippet.contains(query),
                "{query}: {}",
                hits[0].snippet
            );
        }
        let decoy = insert_message(
            &database,
            &chat.id,
            "user",
            r"100ZZZqliteral and C language",
            "complete",
            None,
            None,
        )
        .unwrap();
        let escaped = search_conversations(&database, r"%_\", false, 200, 0).unwrap();
        assert!(!escaped
            .iter()
            .any(|r| r.message_id.as_deref() == Some(&decoy.id)));
        assert_eq!(
            search_conversations(&database, "C++", false, 1, 0)
                .unwrap()
                .len(),
            1
        );
        assert!(search_conversations(&database, "C++", false, 50, 200)
            .unwrap()
            .is_empty());
    }
    #[test]
    fn search_indexes_v07_history_and_tracks_all_mutations() {
        let database = memory_database();
        let chat = fixture_chat(&database);
        let message = insert_message(
            &database,
            &chat.id,
            "assistant",
            "Café eigenvectors and stochastic matrices",
            "complete",
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            search_conversations(&database, "cafe eigen", false, 50, 0).unwrap()[0]
                .message_id
                .as_deref(),
            Some(message.id.as_str())
        );
        with_db(&database, |c| {
            c.execute("UPDATE conversations SET title='Spectral analysis' WHERE id=?1",[&chat.id])?;
            c.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES ('f','matrix-notes.md','text/markdown','text','f',0,'hash','2026-10-07')",[])?;
            c.execute("INSERT INTO message_attachments VALUES (?1,'f',0)",[&message.id])?;
            Ok(())
        }).unwrap();
        assert_eq!(
            search_conversations(&database, "spectral", false, 50, 0).unwrap()[0].category,
            "metadata"
        );
        assert_eq!(
            search_conversations(&database, "matrix notes", false, 50, 0).unwrap()[0].category,
            "attachment"
        );
        let folder = save_folder(&database, None, "Linear algebra".into()).unwrap();
        with_db(&database, |c| {
            c.execute(
                "UPDATE conversations SET folder_id=?2 WHERE id=?1",
                params![chat.id, folder.id],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(!search_conversations(&database, "algebra", false, 50, 0)
            .unwrap()
            .is_empty());
        save_folder(&database, Some(folder.id.clone()), "Probability".into()).unwrap();
        assert!(search_conversations(&database, "algebra", false, 50, 0)
            .unwrap()
            .is_empty());
        assert!(
            !search_conversations(&database, "probability", false, 50, 0)
                .unwrap()
                .is_empty()
        );
        let assistant = save_assistant(
            &database,
            AssistantInput {
                id: None,
                name: "Tutor".into(),
                description: "".into(),
                avatar: "".into(),
                instructions: "".into(),
                provider_id: "openrouter".into(),
                model_id: "fixture".into(),
                generation_settings: json!({}),
            },
        )
        .unwrap();
        with_db(&database, |c| {
            c.execute(
                "UPDATE conversations SET assistant_id=?2 WHERE id=?1",
                params![chat.id, assistant.id],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(!search_conversations(&database, "tutor", false, 50, 0)
            .unwrap()
            .is_empty());
        with_db(&database, |c| {
            c.execute(
                "UPDATE assistants SET name='Lecturer' WHERE id=?1",
                [&assistant.id],
            )?;
            c.execute(
                "UPDATE messages SET content='Revised answer' WHERE id=?1",
                [&message.id],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(search_conversations(&database, "tutor", false, 50, 0)
            .unwrap()
            .is_empty());
        assert!(!search_conversations(&database, "lecturer", false, 50, 0)
            .unwrap()
            .is_empty());
        assert!(
            search_conversations(&database, "eigenvectors", false, 50, 0)
                .unwrap()
                .is_empty()
        );
        assert!(!search_conversations(&database, "revised", false, 50, 0)
            .unwrap()
            .is_empty());
        let branch = branch_conversation(&database, &chat.id, &message.id).unwrap();
        delete_conversation(&database, &chat.id).unwrap();
        assert_eq!(
            search_conversations(&database, "revised", false, 50, 0).unwrap()[0].conversation_id,
            branch.id
        );
        with_db(&database, |c| {
            c.execute(
                "DELETE FROM message_attachments WHERE attachment_id='f'",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(
            search_conversations(&database, "matrix notes", false, 50, 0)
                .unwrap()
                .is_empty()
        );
        assert!(search_conversations(&database, "\" OR * NEAR(", false, 50, 0).is_ok());
        delete_conversation(&database, &branch.id).unwrap();
        assert!(search_conversations(&database, "revised", false, 50, 0)
            .unwrap()
            .is_empty());
        with_db(&database, |c| {
            c.execute(
                "INSERT INTO conversation_fts(conversation_fts, rank) VALUES ('integrity-check',1)",
                [],
            )?;
            assert_eq!(
                c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))?,
                0
            );
            Ok(())
        })
        .unwrap();
    }

    fn web_fixture(provider: &str) -> crate::web::WebResult {
        use crate::web::{Citation, WebActivity, WebCost, WebResult, WebSource};
        WebResult {
            enabled: true,
            used: true,
            search_calls: Some(1),
            fetch_calls: Some(1),
            sources: vec![
                WebSource {
                    id: "s1".into(),
                    url: "https://example.org/current?version=1".into(),
                    title: "Current documentation".into(),
                    position: 0,
                    cited: true,
                },
                WebSource {
                    id: "s2".into(),
                    url: "https://example.org/consulted".into(),
                    title: "Documentation with an unpositioned citation".into(),
                    position: 1,
                    cited: true,
                },
                WebSource {
                    id: "s3".into(),
                    url: "https://example.org/other".into(),
                    title: "Other consulted documentation".into(),
                    position: 2,
                    cited: false,
                },
            ],
            citations: vec![
                Citation {
                    source_id: "s1".into(),
                    start_index: Some(0),
                    end_index: Some(4),
                    position: 0,
                    index_unit: "unicode-scalar".into(),
                },
                Citation {
                    source_id: "s1".into(),
                    start_index: Some(6),
                    end_index: Some(7),
                    position: 1,
                    index_unit: "unicode-scalar".into(),
                },
                Citation {
                    source_id: "s2".into(),
                    start_index: None,
                    end_index: None,
                    position: 2,
                    index_unit: "unicode-scalar".into(),
                },
            ],
            activity: vec![
                WebActivity {
                    provider_id: provider.into(),
                    action: "search".into(),
                    engine: Some("exa".into()),
                    query: Some("current documentation".into()),
                    url: None,
                    tool_call_id: Some("search-1".into()),
                    sequence: 0,
                },
                WebActivity {
                    provider_id: provider.into(),
                    action: "open_page".into(),
                    engine: None,
                    query: None,
                    url: Some("https://example.org/current?version=1".into()),
                    tool_call_id: Some("read-1".into()),
                    sequence: 1,
                },
            ],
            warning: Some("One citation had no reliable span".into()),
            cost: WebCost {
                estimated_cost_usd: Some(0.01),
                cost_source: Some("local-estimate".into()),
                pricing_snapshot: Some(json!({"verifiedAt":"2026-10-04","usdPerSearch":0.01})),
                ..Default::default()
            },
        }
    }

    fn finish_web(
        database: &Db,
        message: &Message,
        status: &str,
        web: &crate::web::WebResult,
        reported: Option<f64>,
        estimated: Option<f64>,
    ) -> AppResult<()> {
        let accounting = crate::cost::Accounting {
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            total_tokens: Some(14),
            service_tier: Some("default".into()),
            reported_cost_usd: reported,
            estimated_cost_usd: estimated,
            cost_source: reported
                .map(|_| "provider-reported".into())
                .or_else(|| estimated.map(|_| "local-estimate".into())),
            pricing_snapshot: estimated.map(|_| json!({"modelAndWebHistoricalEstimate":true})),
        };
        finish_message(
            database,
            &message.id,
            MessageOutcome {
                content: "Café 🌍𐐀 **documented**",
                status,
                model: None,
                prompt_tokens: Some(10),
                completion_tokens: Some(4),
                reasoning_tokens: Some(1),
                cost_usd: reported.or(estimated),
                request_id: Some("response-1"),
                error: (status != "complete").then_some("Interrupted after web activity"),
                provider_state: Some("[]"),
                accounting: Some(&accounting),
                web: Some(web),
            },
        )
    }

    #[test]
    fn representative_v060_migration_preserves_text_attachments_and_off_defaults() {
        let directory = std::env::temp_dir().join(format!("personal-chat-v060-{}", new_id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("personal-chat.sqlite3");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
            old.execute_batch(include_str!("../migrations/003_providers.sql"))
                .unwrap();
            old.execute_batch(include_str!(
                "../migrations/004_preserve_assistant_chats.sql"
            ))
            .unwrap();
            old.execute_batch(include_str!("../migrations/005_model_intelligence.sql"))
                .unwrap();
            old.execute_batch(include_str!(
                "../migrations/006_attachments_and_branches.sql"
            ))
            .unwrap();
            old.execute_batch(r#"PRAGMA foreign_keys=ON;
                INSERT INTO conversations(id,title,provider_id,model_id,generation_settings,created_at,updated_at)
                VALUES ('c','Existing','openrouter','model','{"temperature":0.4}','2026-10-01','2026-10-01');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reported_cost_usd,cost_source)
                VALUES ('u','c','user','Exact original text','complete','2026-10-01',NULL,NULL,NULL,NULL,NULL,NULL),
                    ('a','c','assistant','Original reply','complete','2026-10-01','openrouter','model',12,8,0.02,'provider-reported');
                INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at,staged)
                VALUES ('file','Original.txt','text/plain','text','owned-file',4,'unchanged-sha256','2026-10-01',0);
                INSERT INTO message_attachments(message_id,attachment_id,position) VALUES ('u','file',0);
                INSERT INTO settings(key,value) VALUES ('personal_instructions','Unchanged instructions');"#).unwrap();
        }
        let database = open(&path).unwrap();
        let chat = get_conversation(&database, "c").unwrap();
        assert_eq!(chat.web_mode, "off");
        assert_eq!(chat.generation_settings, json!({"temperature":0.4}));
        let messages = list_messages(&database, "c").unwrap();
        assert_eq!(messages[0].content, "Exact original text");
        assert_eq!(messages[0].attachments.len(), 1);
        assert_eq!(messages[0].attachments[0].original_name, "Original.txt");
        assert_eq!(messages[1].content, "Original reply");
        assert_eq!(messages[1].reported_cost_usd, Some(0.02));
        assert!(messages.iter().all(|message| message.web.is_none()));
        assert_eq!(
            setting(&database, "personal_instructions")
                .unwrap()
                .as_deref(),
            Some("Unchanged instructions")
        );
        assert_eq!(
            web_settings(&database).unwrap(),
            crate::web::WebSettings::default()
        );
        assert_eq!(
            with_db(&database, |c| c
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
            .unwrap(),
            8
        );
        assert_eq!(
            with_db(&database, |c| c.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
        drop(database);
        // Reopening is idempotent and never enables old conversation web access.
        let database = open(&path).unwrap();
        assert_eq!(get_conversation(&database, "c").unwrap().web_mode, "off");
        drop(database);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn web_metadata_round_trips_and_branch_remains_independent_and_nonbillable() {
        let path = std::env::temp_dir().join(format!("personal-chat-web-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
        update_conversation(
            &database,
            &chat.id,
            serde_json::from_value(json!({"webMode":"auto"})).unwrap(),
        )
        .unwrap();
        insert_message(
            &database,
            &chat.id,
            "user",
            "Current documentation?",
            "complete",
            None,
            None,
        )
        .unwrap();
        let answer = insert_message(
            &database,
            &chat.id,
            "assistant",
            "",
            "partial",
            Some("openai"),
            Some("model"),
        )
        .unwrap();
        let web = web_fixture("openai");
        finish_web(&database, &answer, "complete", &web, None, Some(0.016)).unwrap();
        let before = usage(
            &database,
            "month",
            None,
            Some("2000-01-01T00:00:00Z"),
            Some("2100-01-01T00:00:00Z"),
        )
        .unwrap();
        let branch = branch_conversation(&database, &chat.id, &answer.id).unwrap();
        assert_eq!(branch.web_mode, "auto");
        let after = usage(
            &database,
            "month",
            None,
            Some("2000-01-01T00:00:00Z"),
            Some("2100-01-01T00:00:00Z"),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&before).unwrap(),
            serde_json::to_value(&after).unwrap()
        );
        drop(database);
        let database = open(&path).unwrap();
        let originals = list_messages(&database, &chat.id).unwrap();
        assert_eq!(originals[1].web.as_ref(), Some(&web));
        let copied = list_messages(&database, &branch.id).unwrap();
        assert_ne!(originals[1].id, copied[1].id);
        assert!(copied[1].history_copy);
        assert!(copied[1].cost_source.is_none());
        let mut copied_web = web.clone();
        copied_web.cost = crate::web::WebCost::default();
        assert_eq!(copied[1].web.as_ref(), Some(&copied_web));
        let nested = branch_conversation(&database, &branch.id, &copied[1].id).unwrap();
        delete_conversation(&database, &chat.id).unwrap();
        assert!(get_conversation(&database, &branch.id)
            .unwrap()
            .branched_from_conversation_id
            .is_none());
        assert_eq!(
            list_messages(&database, &branch.id).unwrap()[1]
                .web
                .as_ref(),
            Some(&copied_web)
        );
        assert_eq!(
            list_messages(&database, &nested.id).unwrap()[1]
                .web
                .as_ref(),
            Some(&copied_web)
        );
        let copied_usage = usage(&database, "conversation", Some(&branch.id), None, None).unwrap();
        assert_eq!(copied_usage.cost_usd, 0.0);
        assert_eq!(copied_usage.web_search_count, 0);
        assert_eq!(copied_usage.unknown_web_cost_count, 0);
        let generated = insert_message(
            &database,
            &branch.id,
            "assistant",
            "",
            "partial",
            Some("openai"),
            Some("model"),
        )
        .unwrap();
        finish_web(&database, &generated, "complete", &web, None, Some(0.016)).unwrap();
        let current = usage(&database, "conversation", Some(&branch.id), None, None).unwrap();
        assert_eq!(current.cost_usd, 0.016);
        assert_eq!(current.web_search_count, 1);
        // Deleting a source cascades its associated inline spans, independently
        // in each message namespace; the branch-of-branch retains its own copy.
        with_db(&database, |c| {
            c.execute(
                "DELETE FROM message_web_sources WHERE message_id=?1 AND id='s1'",
                [&copied[1].id],
            )?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            list_messages(&database, &branch.id).unwrap()[1]
                .web
                .as_ref()
                .unwrap()
                .citations
                .len(),
            1
        );
        assert_eq!(
            list_messages(&database, &nested.id).unwrap()[1]
                .web
                .as_ref()
                .unwrap()
                .citations
                .len(),
            3
        );
        delete_conversation(&database, &branch.id).unwrap();
        delete_conversation(&database, &nested.id).unwrap();
        for table in [
            "message_web",
            "message_web_sources",
            "message_citations",
            "web_activity",
        ] {
            assert_eq!(
                with_db(&database, |c| c.query_row(
                    &format!("SELECT count(*) FROM {table}"),
                    [],
                    |r| r.get::<_, i64>(0)
                ))
                .unwrap(),
                0
            );
        }
        assert_eq!(
            with_db(&database, |c| c.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn final_text_and_web_provenance_commit_atomically() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-web-atomic-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
        let answer = insert_message(
            &database,
            &chat.id,
            "assistant",
            "Existing partial text",
            "partial",
            Some("openai"),
            Some("model"),
        )
        .unwrap();
        let mut web = web_fixture("openai");
        web.citations[0].source_id = "missing-source".into();
        assert!(finish_web(&database, &answer, "complete", &web, None, Some(0.016)).is_err());
        let unchanged = &list_messages(&database, &chat.id).unwrap()[0];
        assert_eq!(unchanged.content, "Existing partial text");
        assert_eq!(unchanged.status, "partial");
        assert!(unchanged.web.is_none());
        assert!(unchanged.estimated_cost_usd.is_none());
        let valid = web_fixture("openai");
        finish_web(&database, &answer, "complete", &valid, None, Some(0.016)).unwrap();
        // Replacing an existing result is also transactional; a broken update
        // cannot delete the previously saved sources or final answer.
        assert!(finish_web(&database, &answer, "failed", &web, None, Some(99.0)).is_err());
        let saved = &list_messages(&database, &chat.id).unwrap()[0];
        assert_eq!(saved.status, "complete");
        assert_eq!(saved.web.as_ref(), Some(&valid));
        assert_eq!(saved.estimated_cost_usd, Some(0.016));
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn web_usage_counts_actual_calls_and_cost_components_once_including_partial_failures() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-web-usage-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
        let mut known = web_fixture("openai");
        known.search_calls = Some(2);
        known.cost.estimated_cost_usd = Some(0.02);
        let mut router = web_fixture("openrouter");
        router.cost = crate::web::WebCost {
            included_in_reported_total: true,
            unknown: true,
            ..Default::default()
        };
        let unused = crate::web::WebResult {
            enabled: true,
            search_calls: Some(0),
            fetch_calls: Some(0),
            ..Default::default()
        };
        let mut partial = web_fixture("openai");
        partial.cost.unknown = true; // Known tool fee; model cost unavailable.
        let mut failed = web_fixture("openai");
        failed.cost = crate::web::WebCost {
            unknown: true,
            ..Default::default()
        };
        let unconfirmed = crate::web::WebResult {
            enabled: true,
            cost: crate::web::WebCost {
                unknown: true,
                ..Default::default()
            },
            ..Default::default()
        };
        for (provider, status, web, reported, estimated) in [
            ("openai", "complete", &known, None, Some(0.026)),
            ("openrouter", "complete", &router, Some(0.07), None),
            ("openai", "complete", &unused, None, Some(0.002)),
            ("openai", "partial", &partial, None, Some(0.01)),
            ("openai", "failed", &failed, None, None),
            ("openrouter", "partial", &unconfirmed, None, None),
            // A known zero tool component is not a known zero total when model
            // usage is unavailable, even if no search actually occurred.
            ("openai", "complete", &unconfirmed, None, Some(0.0)),
        ] {
            let answer = insert_message(
                &database,
                &chat.id,
                "assistant",
                "",
                "partial",
                Some(provider),
                Some("model"),
            )
            .unwrap();
            finish_web(&database, &answer, status, web, reported, estimated).unwrap();
        }
        let totals = usage(&database, "conversation", Some(&chat.id), None, None).unwrap();
        assert!((totals.cost_usd - 0.108).abs() < 1e-12);
        assert_eq!(totals.reported_cost_usd, 0.07);
        assert!((totals.estimated_cost_usd - 0.038).abs() < 1e-12);
        assert_eq!(totals.web_search_count, 5);
        assert_eq!(totals.web_response_count, 4);
        assert_eq!(totals.web_enabled_response_count, 7);
        assert_eq!(totals.reported_web_cost_usd, 0.0);
        assert_eq!(totals.estimated_web_cost_usd, 0.03);
        assert_eq!(totals.unknown_web_cost_count, 5);
        assert_eq!(totals.inseparable_web_cost_count, 1);
        assert_eq!(totals.unknown_cost_count, 4);
        assert_eq!(totals.prompt_tokens, 70);
        assert_eq!(totals.completion_tokens, 28);
        assert_eq!(
            totals.cost_usd,
            totals.reported_cost_usd + totals.estimated_cost_usd
        );
        let monthly = usage(
            &database,
            "month",
            None,
            Some("2000-01-01T00:00:00Z"),
            Some("2100-01-01T00:00:00Z"),
        )
        .unwrap();
        assert_eq!(monthly.cost_usd, totals.cost_usd);
        assert_eq!(monthly.web_search_count, totals.web_search_count);
        assert_eq!(
            totals
                .by_model
                .iter()
                .map(|route| route.web_search_count)
                .sum::<i64>(),
            5
        );
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn web_preferences_validate_without_changing_other_settings_or_creating_chats() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-web-settings-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        set_setting(&database, "personal_instructions", "Keep this").unwrap();
        let valid = crate::web::WebSettings {
            openrouter_search_engine: "parallel".into(),
            max_tool_calls: 5,
        };
        save_web_settings(&database, &valid).unwrap();
        assert_eq!(web_settings(&database).unwrap(), valid);
        assert!(list_conversations(&database).unwrap().is_empty());
        for invalid in [
            crate::web::WebSettings {
                max_tool_calls: 100,
                ..valid.clone()
            },
            crate::web::WebSettings {
                openrouter_search_engine: "unsupported".into(),
                ..valid.clone()
            },
        ] {
            assert!(save_web_settings(&database, &invalid).is_err());
            assert_eq!(web_settings(&database).unwrap(), valid);
        }
        set_setting(&database, "max_web_tool_calls", "100").unwrap();
        assert_eq!(web_settings(&database).unwrap().max_tool_calls, 3);
        assert_eq!(
            web_settings(&database).unwrap().openrouter_search_engine,
            "parallel"
        );
        let input: StartChatInput = serde_json::from_value(
            json!({"providerId":"openai","modelId":"model","generationSettings":{}}),
        )
        .unwrap();
        assert_eq!(input.web_mode, "off");
        let chat = start_chat(&database, input, "First turn").unwrap();
        assert_eq!(chat.conversation.web_mode, "off");
        let bad_patch: ConversationPatch = serde_json::from_value(json!({"webMode":"on"})).unwrap();
        assert!(update_conversation(&database, &chat.conversation.id, bad_patch).is_err());
        assert_eq!(
            get_conversation(&database, &chat.conversation.id)
                .unwrap()
                .web_mode,
            "off"
        );
        assert_eq!(
            setting(&database, "personal_instructions")
                .unwrap()
                .as_deref(),
            Some("Keep this")
        );
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn web_usage_respects_the_same_local_calendar_boundaries_as_model_cost() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-web-period-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
        let web = web_fixture("openai");
        for timestamp in [
            "2026-10-01T02:59:59.999Z",
            "2026-10-01T03:00:00Z",
            "2026-10-02T03:00:00Z",
        ] {
            let answer = insert_message(
                &database,
                &chat.id,
                "assistant",
                "",
                "partial",
                Some("openai"),
                Some("model"),
            )
            .unwrap();
            finish_web(&database, &answer, "complete", &web, None, Some(0.016)).unwrap();
            with_db(&database, |c| {
                c.execute(
                    "UPDATE messages SET created_at=?2 WHERE id=?1",
                    params![answer.id, timestamp],
                )?;
                Ok(())
            })
            .unwrap();
        }
        let totals = usage(
            &database,
            "day",
            None,
            Some("2026-10-01T00:00:00-03:00"),
            Some("2026-10-01T23:59:59.999-03:00"),
        )
        .unwrap();
        assert_eq!(totals.cost_usd, 0.016);
        assert_eq!(totals.estimated_web_cost_usd, 0.01);
        assert_eq!(totals.web_search_count, 1);
        assert_eq!(totals.web_response_count, 1);
        assert_eq!(totals.prompt_tokens, 10);
        drop(database);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn representative_v052_migration_preserves_text_history_and_accounting() {
        let directory = std::env::temp_dir().join(format!("personal-chat-v052-{}", new_id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("personal-chat.sqlite3");
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
            old.execute_batch(include_str!("../migrations/003_providers.sql"))
                .unwrap();
            old.execute_batch(include_str!(
                "../migrations/004_preserve_assistant_chats.sql"
            ))
            .unwrap();
            old.execute_batch(include_str!("../migrations/005_model_intelligence.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys=ON; INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Existing','openrouter','model','2026-10-01','2026-10-01'); INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reported_cost_usd,cost_source) VALUES ('u','c','user','Original text','complete','2026-10-01',NULL,NULL,NULL,NULL,NULL,NULL),('a','c','assistant','Original reply','complete','2026-10-01','openrouter','model',12,8,0.02,'provider-reported');").unwrap();
        }
        let database = open(&path).unwrap();
        let messages = list_messages(&database, "c").unwrap();
        assert_eq!(messages[0].content, "Original text");
        assert_eq!(messages[1].content, "Original reply");
        assert!(messages
            .iter()
            .all(|m| m.attachments.is_empty() && !m.history_copy));
        let chat = get_conversation(&database, "c").unwrap();
        assert!(chat.branched_from_conversation_id.is_none());
        assert!(chat.branched_from_message_id.is_none());
        let summary = usage(&database, "conversation", Some("c"), None, None).unwrap();
        assert_eq!(summary.prompt_tokens, 12);
        assert_eq!(summary.completion_tokens, 8);
        assert_eq!(summary.reported_cost_usd, 0.02);
        assert_eq!(
            with_db(&database, |c| c
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
            .unwrap(),
            8
        );
        assert_eq!(
            with_db(&database, |c| c.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
        drop(database);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn durable_chat_and_folder_lifecycle() {
        let path = std::env::temp_dir().join(format!("personal-chat-test-{}.sqlite3", new_id()));
        {
            let database = open(&path).unwrap();
            set_setting(&database, "personal_instructions", "Be concise").unwrap();
            let assistant = save_assistant(
                &database,
                AssistantInput {
                    id: None,
                    name: "SQL Tutor".into(),
                    description: String::new(),
                    avatar: String::new(),
                    instructions: "Give hints".into(),
                    provider_id: "openrouter".into(),
                    model_id: "example/model".into(),
                    generation_settings: json!({"temperature":0.4}),
                },
            )
            .unwrap();
            let folder = save_folder(&database, None, "Studies".into()).unwrap();
            let conversation = create_conversation(&database, Some(&assistant.id), None).unwrap();
            assert_eq!(conversation.generation_settings["temperature"], 0.4);
            update_conversation(
                &database,
                &conversation.id,
                ConversationPatch {
                    title: Some("Joins".into()),
                    folder_id: Some(Some(folder.id.clone())),
                    pinned: Some(true),
                    archived: None,
                    provider_id: None,
                    model_id: Some("other/model".into()),
                    generation_settings: Some(json!({})),
                    web_mode: None,
                },
            )
            .unwrap();
            let user = insert_message(
                &database,
                &conversation.id,
                "user",
                "How?",
                "complete",
                None,
                None,
            )
            .unwrap();
            let response = insert_message(
                &database,
                &conversation.id,
                "assistant",
                "Use a join",
                "partial",
                Some("openrouter"),
                Some("other/model"),
            )
            .unwrap();
            let accounting = crate::cost::Accounting {
                cached_input_tokens: Some(2),
                cache_write_input_tokens: Some(1),
                total_tokens: Some(15),
                service_tier: None,
                reported_cost_usd: Some(0.001),
                estimated_cost_usd: None,
                cost_source: Some("provider-reported".into()),
                pricing_snapshot: None,
            };
            finish_message(
                &database,
                &response.id,
                MessageOutcome {
                    content: "Use a join",
                    status: "complete",
                    model: None,
                    prompt_tokens: Some(10),
                    completion_tokens: Some(5),
                    reasoning_tokens: None,
                    cost_usd: Some(0.001),
                    request_id: Some("gen-1"),
                    error: None,
                    provider_state: None,
                    accounting: Some(&accounting),
                    web: None,
                },
            )
            .unwrap();
            assert_eq!(
                list_messages(&database, &conversation.id).unwrap()[0].id,
                user.id
            );
            delete_folder(&database, &folder.id).unwrap();
            assert!(get_conversation(&database, &conversation.id)
                .unwrap()
                .folder_id
                .is_none());
        }
        {
            let database = open(&path).unwrap();
            assert_eq!(
                setting(&database, "personal_instructions")
                    .unwrap()
                    .as_deref(),
                Some("Be concise")
            );
            let conversations = list_conversations(&database).unwrap();
            assert_eq!(conversations[0].title, "Joins");
            assert_eq!(conversations[0].model_id, "other/model");
            assert_eq!(
                list_messages(&database, &conversations[0].id)
                    .unwrap()
                    .len(),
                2
            );
            let totals = usage(
                &database,
                "conversation",
                Some(&conversations[0].id),
                None,
                None,
            )
            .unwrap();
            assert_eq!(totals.completion_tokens, 5);
            assert_eq!(totals.prompt_tokens, 10);
            assert_eq!(totals.cached_input_tokens, 2);
            assert_eq!(totals.cache_write_input_tokens, 1);
            assert_eq!(totals.by_model[0].cached_input_tokens, 2);
            assert_eq!(totals.by_model[0].cache_write_input_tokens, 1);
            assert!((totals.cost_usd - 0.001).abs() < 0.000001);
            assert_eq!(totals.reported_cost_usd, 0.001);
            let response = &list_messages(&database, &conversations[0].id).unwrap()[1];
            assert_eq!(response.cached_input_tokens, Some(2));
            assert_eq!(response.cache_write_input_tokens, Some(1));
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn upgrades_existing_model_cache() {
        let path = std::env::temp_dir().join(format!("personal-chat-upgrade-{}.sqlite3", new_id()));
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.pragma_update(None, "user_version", 1).unwrap();
            old.execute("INSERT INTO model_cache(id,name,fetched_at) VALUES ('old/model','Old model','2026-01-01')", []).unwrap();
        }
        {
            let database = open(&path).unwrap();
            let models = list_models(&database).unwrap();
            assert_eq!(models[0].id, "old/model");
            assert!(models[0].reasoning.is_none());
            assert_eq!(
                with_db(&database, |c| c.query_row(
                    "PRAGMA user_version",
                    [],
                    |row| row.get::<_, i64>(0)
                ))
                .unwrap(),
                8
            );
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn migrates_v2_data_and_keeps_provider_routes_distinct() {
        let path = std::env::temp_dir().join(format!("personal-chat-v2-{}.sqlite3", new_id()));
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
                .unwrap();
            old.pragma_update(None, "user_version", 2).unwrap();
            old.execute_batch("INSERT INTO settings VALUES ('api_key','legacy-key');
              INSERT INTO assistants(id,name,model_id,created_at,updated_at) VALUES ('a','Tutor','same','t','t');
              INSERT INTO conversations(id,assistant_id,model_id,created_at,updated_at) VALUES ('c','a','same','t','t');
              INSERT INTO messages(id,conversation_id,role,content,created_at,model_id) VALUES ('m','c','assistant','answer','t','same');
              INSERT INTO model_cache(id,name,fetched_at) VALUES ('same','Old model','t');").unwrap();
        }
        {
            let database = open(&path).unwrap();
            assert_eq!(
                setting(&database, "openrouter_api_key").unwrap().as_deref(),
                Some("legacy-key")
            );
            assert!(setting(&database, "api_key").unwrap().is_none());
            assert_eq!(
                get_assistant(&database, "a").unwrap().provider_id,
                "openrouter"
            );
            assert_eq!(
                get_conversation(&database, "c").unwrap().provider_id,
                "openrouter"
            );
            assert_eq!(
                list_messages(&database, "c").unwrap()[0]
                    .provider_id
                    .as_deref(),
                Some("openrouter")
            );
            let quick = create_conversation(&database, None, Some(("openai", "same"))).unwrap();
            assert!(quick.assistant_id.is_none());
            let direct = Model {
                provider_id: "openai".into(),
                id: "same".into(),
                name: "Direct".into(),
                context_length: None,
                prompt_price: None,
                completion_price: None,
                supported_parameters: vec![],
                reasoning: None,
                responses_compatible: None,
                fetched_at: "t".into(),
                metadata: json!({}),
            };
            replace_models(&database, "openai", &[direct]).unwrap();
            let models = list_models(&database).unwrap();
            assert_eq!(models.len(), 2);
            assert!(models
                .iter()
                .any(|model| model.provider_id == "openrouter" && model.id == "same"));
            assert!(models
                .iter()
                .any(|model| model.provider_id == "openai" && model.id == "same"));
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn ordinary_and_assistant_conversations_keep_independent_defaults() {
        let path = std::env::temp_dir().join(format!("personal-chat-routes-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let assistant = save_assistant(
            &database,
            AssistantInput {
                id: None,
                name: "Tutor".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: "Hints".into(),
                provider_id: "openai".into(),
                model_id: "gpt-5.1".into(),
                generation_settings: json!({"reasoning":{"effort":"high"}}),
            },
        )
        .unwrap();
        let specialised = create_conversation(&database, Some(&assistant.id), None).unwrap();
        assert_eq!(specialised.provider_id, "openai");
        assert_eq!(
            specialised.generation_settings["reasoning"]["effort"],
            "high"
        );
        let ordinary =
            create_conversation(&database, None, Some(("openrouter", "route/model"))).unwrap();
        assert!(ordinary.assistant_id.is_none());
        assert_eq!(ordinary.provider_id, "openrouter");
        update_conversation(
            &database,
            &specialised.id,
            ConversationPatch {
                title: None,
                folder_id: None,
                pinned: None,
                archived: None,
                provider_id: Some("openrouter".into()),
                model_id: Some("other".into()),
                generation_settings: Some(json!({})),
                web_mode: None,
            },
        )
        .unwrap();
        assert_eq!(
            get_assistant(&database, &assistant.id).unwrap().model_id,
            "gpt-5.1"
        );
        for (conversation, provider, cost) in [
            (&ordinary, "openrouter", Some(0.02)),
            (&specialised, "openai", None),
        ] {
            let message = insert_message(
                &database,
                &conversation.id,
                "assistant",
                "Reply",
                "partial",
                Some(provider),
                Some("same"),
            )
            .unwrap();
            finish_message(
                &database,
                &message.id,
                MessageOutcome {
                    content: "Reply",
                    status: "complete",
                    model: None,
                    prompt_tokens: Some(4),
                    completion_tokens: Some(2),
                    reasoning_tokens: None,
                    cost_usd: cost,
                    request_id: None,
                    error: None,
                    provider_state: None,
                    accounting: None,
                    web: None,
                },
            )
            .unwrap();
            if let Some(cost) = cost {
                with_db(&database, |c| {
                    c.execute("UPDATE messages SET reported_cost_usd=?2,cost_source='provider-reported' WHERE id=?1", params![message.id,cost])?;
                    Ok(())
                }).unwrap();
            }
        }
        let totals = usage(
            &database,
            "month",
            None,
            Some("2000-01-01T00:00:00Z"),
            Some(&now()),
        )
        .unwrap();
        assert_eq!(totals.by_model.len(), 2);
        assert_eq!(totals.unknown_cost_count, 1);
        assert!((totals.cost_usd - 0.02).abs() < 0.00001);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn v3_database_upgrades_and_assistant_deletion_preserves_every_chat_field() {
        let path = std::env::temp_dir().join(format!("personal-chat-v3-{}.sqlite3", new_id()));
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
            old.execute_batch(include_str!("../migrations/003_providers.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys = ON").unwrap();
            old.pragma_update(None, "user_version", 3).unwrap();
            old.execute_batch(r#"INSERT INTO assistants(id,name,provider_id,model_id,created_at,updated_at) VALUES ('a','Tutor','openai','gpt-5.1','t','t');
                INSERT INTO folders(id,name,created_at) VALUES ('f','Study','t');
                INSERT INTO conversations(id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at)
                VALUES ('c','a','Important','f',1,1,'openai','gpt-5.1','{"reasoning":{"effort":"high"}}','t','t');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cost_usd,request_id,provider_state)
                VALUES ('m','c','assistant','Answer','complete','t','openai','gpt-5.1',12,8,3,0.02,'resp_1','[]');"#).unwrap();
        }
        let database = open(&path).unwrap();
        assert_eq!(
            with_db(&database, |c| c
                .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
            .unwrap(),
            8
        );
        delete_assistant(&database, "a").unwrap();
        let chat = get_conversation(&database, "c").unwrap();
        assert!(chat.assistant_id.is_none());
        assert_eq!(chat.title, "Important");
        assert_eq!(chat.folder_id.as_deref(), Some("f"));
        assert!(chat.pinned && chat.archived);
        assert_eq!(
            (chat.provider_id.as_str(), chat.model_id.as_str()),
            ("openai", "gpt-5.1")
        );
        assert_eq!(chat.generation_settings["reasoning"]["effort"], "high");
        let message = &list_messages(&database, "c").unwrap()[0];
        assert_eq!(message.content, "Answer");
        assert_eq!(message.prompt_tokens, Some(12));
        assert_eq!(message.completion_tokens, Some(8));
        assert_eq!(message.reasoning_tokens, Some(3));
        assert_eq!(message.cost_usd, Some(0.02));
        assert_eq!(message.cost_source, None);
        assert_eq!(message.request_id.as_deref(), Some("resp_1"));
        assert_eq!(message.provider_state.as_deref(), Some("[]"));
        assert_eq!(
            with_db(&database, |c| c.query_row(
                "SELECT count(*) FROM pragma_foreign_key_check",
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn v4_cost_migration_reports_old_router_cost_and_keeps_direct_unknown() {
        let path = std::env::temp_dir().join(format!("personal-chat-v4-cost-{}.sqlite3", new_id()));
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(include_str!("../migrations/001_initial.sql"))
                .unwrap();
            old.execute_batch(include_str!("../migrations/002_model_reasoning.sql"))
                .unwrap();
            old.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
            old.execute_batch(include_str!("../migrations/003_providers.sql"))
                .unwrap();
            old.execute_batch(include_str!(
                "../migrations/004_preserve_assistant_chats.sql"
            ))
            .unwrap();
            old.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            old.execute_batch(r#"INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at)
                VALUES ('c','Old chat','openrouter','example/model','2026-09-30','2026-09-30');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,cost_usd)
                VALUES ('r','c','assistant','Router','complete','2026-09-30','openrouter','example/model',10,2,0.03),
                       ('o','c','assistant','Direct','complete','2026-09-30','openai','gpt-5.1',10,2,NULL);"#).unwrap();
        }
        let database = open(&path).unwrap();
        let messages = list_messages(&database, "c").unwrap();
        assert_eq!(messages[0].reported_cost_usd, Some(0.03));
        assert_eq!(
            messages[0].cost_source.as_deref(),
            Some("provider-reported")
        );
        assert_eq!(messages[1].cost_source, None);
        let fresh = insert_message(
            &database,
            "c",
            "assistant",
            "Estimated",
            "partial",
            Some("openai"),
            Some("gpt-6.1-sol"),
        )
        .unwrap();
        let accounting = crate::cost::Accounting {
            cached_input_tokens: Some(7),
            cache_write_input_tokens: Some(3),
            total_tokens: Some(22),
            service_tier: Some("default".into()),
            reported_cost_usd: None,
            estimated_cost_usd: Some(0.004),
            cost_source: Some("local-estimate".into()),
            pricing_snapshot: Some(
                json!({"providerId":"openai","modelId":"gpt-6.1-sol","rates":{"input":2.0}}),
            ),
        };
        finish_message(
            &database,
            &fresh.id,
            MessageOutcome {
                content: "Estimated",
                status: "complete",
                model: None,
                prompt_tokens: Some(20),
                completion_tokens: Some(2),
                reasoning_tokens: Some(1),
                cost_usd: Some(0.004),
                request_id: Some("resp_new"),
                error: None,
                provider_state: None,
                accounting: Some(&accounting),
                web: None,
            },
        )
        .unwrap();
        let saved = list_messages(&database, "c").unwrap();
        assert_eq!(saved[2].cache_write_input_tokens, Some(3));
        assert_eq!(saved[2].service_tier.as_deref(), Some("default"));
        assert_eq!(saved[2].estimated_cost_usd, Some(0.004));
        assert_eq!(
            saved[2].pricing_snapshot.as_ref().unwrap()["rates"]["input"],
            2.0
        );
        let summary = usage(&database, "conversation", Some("c"), None, None).unwrap();
        assert_eq!(summary.reported_cost_usd, 0.03);
        assert_eq!(summary.estimated_cost_usd, 0.004);
        assert_eq!(summary.unknown_cost_count, 1);
        assert_eq!(summary.prompt_tokens, 40);
        assert_eq!(summary.completion_tokens, 6);
        assert_eq!(summary.reasoning_tokens, 1);
        assert_eq!(summary.cached_input_tokens, 7);
        assert_eq!(summary.cache_write_input_tokens, 3);
        assert!((summary.cost_usd - 0.034).abs() < 1e-10);
        assert_eq!(
            summary.cost_usd,
            summary.reported_cost_usd + summary.estimated_cost_usd
        );
        assert_eq!(summary.by_model.len(), 3);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn folder_patch_distinguishes_omission_assignment_and_removal() {
        let omitted: ConversationPatch =
            serde_json::from_value(json!({"title":"Renamed"})).unwrap();
        assert_eq!(omitted.folder_id, None);
        let assigned: ConversationPatch =
            serde_json::from_value(json!({"folderId":"folder"})).unwrap();
        assert_eq!(assigned.folder_id, Some(Some("folder".into())));
        let removed: ConversationPatch = serde_json::from_value(json!({"folderId":null})).unwrap();
        assert_eq!(removed.folder_id, Some(None));
        let path = std::env::temp_dir().join(format!("personal-chat-folder-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let folder = save_folder(&database, None, "University".into()).unwrap();
        let chat = create_conversation(&database, None, Some(("openrouter", "model"))).unwrap();
        update_conversation(
            &database,
            &chat.id,
            serde_json::from_value(json!({"folderId":folder.id})).unwrap(),
        )
        .unwrap();
        assert_eq!(
            get_conversation(&database, &chat.id).unwrap().folder_id,
            Some(folder.id)
        );
        update_conversation(&database, &chat.id, omitted).unwrap();
        assert!(get_conversation(&database, &chat.id)
            .unwrap()
            .folder_id
            .is_some());
        update_conversation(&database, &chat.id, removed).unwrap();
        assert!(get_conversation(&database, &chat.id)
            .unwrap()
            .folder_id
            .is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn calendar_usage_obeys_explicit_local_boundaries_and_excludes_future_and_partial_rows() {
        let path = std::env::temp_dir().join(format!("personal-chat-period-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let chat = create_conversation(&database, None, Some(("openrouter", "same"))).unwrap();
        with_db(&database, |c| {
            for (id, timestamp, status, source, reported, estimated, legacy) in [
                ("before", "2026-10-01T02:59:59.999+00:00", "complete", Some("provider-reported"), Some(10.0), None, Some(10.0)),
                ("start", "2026-10-01T03:00:00+00:00", "complete", Some("provider-reported"), Some(0.2), None, Some(0.2)),
                ("estimate", "2026-10-01T04:00:00.123+00:00", "complete", Some("local-estimate"), None, Some(0.1), Some(0.1)),
                ("unknown", "2026-10-01T05:00:00+00:00", "complete", None, None, None, Some(99.0)),
                ("future", "2026-10-01T13:00:00+00:00", "complete", Some("provider-reported"), Some(10.0), None, Some(10.0)),
                ("partial", "2026-10-01T06:00:00+00:00", "partial", Some("provider-reported"), Some(10.0), None, Some(10.0)),
            ] {
                let provider = if source == Some("local-estimate") { "openai" } else { "openrouter" };
                c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cached_input_tokens,cache_write_input_tokens,cost_source,reported_cost_usd,estimated_cost_usd,cost_usd)
                    VALUES (?1,?2,'assistant','Answer',?3,?4,?5,'same',100,20,5,30,10,?6,?7,?8,?9)",
                    params![id,chat.id,status,timestamp,provider,source,reported,estimated,legacy])?;
            }
            Ok(())
        }).unwrap();
        for scope in ["day", "month"] {
            let totals = usage(
                &database,
                scope,
                None,
                Some("2026-10-01T00:00:00-03:00"),
                Some("2026-10-01T12:00:00.000Z"),
            )
            .unwrap();
            assert_eq!(totals.prompt_tokens, 300);
            assert_eq!(totals.completion_tokens, 60);
            assert_eq!(totals.reasoning_tokens, 15);
            assert_eq!(totals.cached_input_tokens, 90);
            assert_eq!(totals.cache_write_input_tokens, 30);
            assert_eq!(totals.unknown_cost_count, 1);
            assert!((totals.cost_usd - 0.3).abs() < 1e-10);
            assert_eq!(
                totals.cost_usd,
                totals.reported_cost_usd + totals.estimated_cost_usd
            );
            assert_eq!(totals.by_model.len(), 2);
            assert_eq!(totals.by_model[0].provider_id, "openrouter");
            assert_eq!(totals.by_model[1].provider_id, "openai");
        }
        assert!(usage(&database, "day", None, None, None).is_err());
        assert!(usage(&database, "month", None, Some("not-a-date"), Some(&now())).is_err());
        assert!(usage(
            &database,
            "day",
            None,
            Some("2026-10-02T00:00:00Z"),
            Some("2026-10-01T00:00:00Z")
        )
        .is_err());
        assert!(usage(&database, "conversation", None, None, None).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn destructive_assistant_delete_and_pending_start_are_explicit() {
        let path = std::env::temp_dir().join(format!("personal-chat-start-{}.sqlite3", new_id()));
        let database = open(&path).unwrap();
        let assistant = save_assistant(
            &database,
            AssistantInput {
                id: None,
                name: "Tutor".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: "Hints".into(),
                provider_id: "openrouter".into(),
                model_id: "model".into(),
                generation_settings: json!({}),
            },
        )
        .unwrap();
        assert!(list_conversations(&database).unwrap().is_empty());
        let invalid = StartChatInput {
            assistant_id: Some(assistant.id.clone()),
            folder_id: Some("missing".into()),
            provider_id: "openrouter".into(),
            model_id: "model".into(),
            generation_settings: json!({}),
            web_mode: "off".into(),
        };
        assert!(start_chat(&database, invalid, "First message").is_err());
        assert!(list_conversations(&database).unwrap().is_empty());
        let started = start_chat(
            &database,
            StartChatInput {
                assistant_id: Some(assistant.id.clone()),
                folder_id: None,
                provider_id: "openrouter".into(),
                model_id: "model".into(),
                generation_settings: json!({"temperature":0.4}),
                web_mode: "off".into(),
            },
            "First message",
        )
        .unwrap();
        assert_eq!(started.conversation.title, "First message");
        assert_eq!(started.user.content, "First message");
        assert_eq!(
            list_messages(&database, &started.conversation.id)
                .unwrap()
                .len(),
            1
        );
        delete_assistant_with_conversations(&database, &assistant.id).unwrap();
        assert!(list_conversations(&database).unwrap().is_empty());
        assert!(list_messages(&database, &started.conversation.id)
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_file(path);
    }
}
