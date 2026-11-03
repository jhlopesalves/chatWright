//! Conversation lifecycle, defaults and transactional branching.

#[cfg(test)]
use crate::db::get_assistant;
use crate::db::messages::{load_messages, message_row, save_message_web, MESSAGE_COLUMNS};
use crate::db::{new_id, now, valid_provider, with_db, AppResult, Db, Message};
use rusqlite::{params, Row};
use serde::{Deserialize, Serialize};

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

pub(super) fn conversation_row(row: &Row<'_>) -> rusqlite::Result<Conversation> {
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
pub(super) const CONVERSATION_COLUMNS: &str = "id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at,branched_from_conversation_id,branched_from_message_id,web_mode";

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

#[cfg(test)]
pub fn start_chat_with_attachments(
    db: &Db,
    input: StartChatInput,
    content: &str,
    attachment_ids: &[String],
) -> AppResult<StartedChat> {
    start_chat_with_request(db, input, content, attachment_ids, &[], || Ok(()))
}

pub fn start_chat_with_request(
    db: &Db,
    input: StartChatInput,
    content: &str,
    attachment_ids: &[String],
    modes: &[crate::generation::RequestMode],
    check_cancelled: impl Fn() -> AppResult<()>,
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
    check_cancelled()?;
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
    super::surfaces::save_modes(&transaction, &user_id, modes, false)?;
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
    user.request_modes = modes.to_vec();
    check_cancelled()?;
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
    if let Some(title) = &patch.title {
        if title.trim().is_empty() {
            return Err("Title is required".into());
        }
    }
    if let Some(provider) = &patch.provider_id {
        if !valid_provider(provider) {
            return Err("Unknown provider".into());
        }
    }
    if let Some(model) = &patch.model_id {
        if model.trim().is_empty() {
            return Err("Model is required".into());
        }
    }
    if let Some(settings) = &patch.generation_settings {
        if !settings.is_object() {
            return Err("Invalid settings".into());
        }
    }
    if let Some(web_mode) = &patch.web_mode {
        validate_web_mode(web_mode)?;
    }
    use rusqlite::types::Value;
    let mut fields = vec![("updated_at", Value::Text(now()))];
    if let Some(title) = patch.title {
        fields.push(("title", Value::Text(title.trim().into())));
    }
    if let Some(folder) = patch.folder_id {
        fields.push(("folder_id", folder.map(Value::Text).unwrap_or(Value::Null)));
    }
    if let Some(pinned) = patch.pinned {
        fields.push(("pinned", Value::Integer(pinned.into())));
    }
    if let Some(archived) = patch.archived {
        fields.push(("archived", Value::Integer(archived.into())));
    }
    if let Some(provider) = patch.provider_id {
        fields.push(("provider_id", Value::Text(provider)));
    }
    if let Some(model) = patch.model_id {
        fields.push(("model_id", Value::Text(model)));
    }
    if let Some(settings) = patch.generation_settings {
        fields.push(("generation_settings", Value::Text(settings.to_string())));
    }
    if let Some(mode) = patch.web_mode {
        fields.push(("web_mode", Value::Text(mode)));
    }
    // Column names are internal constants; every supplied value is bound. Only
    // supplied fields participate, so unrelated concurrent patches survive.
    let assignments = fields
        .iter()
        .map(|(name, _)| format!("{name}=?"))
        .collect::<Vec<_>>()
        .join(",");
    let mut values = fields
        .into_iter()
        .map(|(_, value)| value)
        .collect::<Vec<_>>();
    values.push(Value::Text(id.into()));
    with_db(db, |c| {
        c.execute(
            &format!("UPDATE conversations SET {assignments} WHERE id=?"),
            rusqlite::params_from_iter(values),
        )?;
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
    branch_prefix(db, conversation_id, message_id, None)
}

/// Fork before a completed user turn, inserting its edited text and sharing the
/// original attachment entities atomically. No historical row is ever updated.
pub fn branch_with_edited_user_message(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
    content: &str,
) -> AppResult<Conversation> {
    if content.trim().is_empty() {
        return Err("Edited message is empty".into());
    }
    branch_prefix(db, conversation_id, message_id, Some(content))
}

fn branch_prefix(
    db: &Db,
    conversation_id: &str,
    message_id: &str,
    edited_content: Option<&str>,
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
    if let Some(content) = edited_content {
        if history[end].role != "user" {
            return Err("Only user messages can be edited".into());
        }
        if history[end].content == content {
            return Err("Edited message is unchanged".into());
        }
    }
    let id = new_id();
    tx.execute("INSERT INTO conversations(id,assistant_id,title,folder_id,provider_id,model_id,generation_settings,created_at,updated_at,branched_from_conversation_id,branched_from_message_id,web_mode) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8,?9,?10,?11)", params![id,source.assistant_id,format!("{} (branch)",source.title),source.folder_id,source.provider_id,source.model_id,source.generation_settings.to_string(),now(),conversation_id,message_id,source.web_mode]).map_err(|e| e.to_string())?;
    let prefix_len = if edited_content.is_some() {
        end
    } else {
        end + 1
    };
    for message in &history[..prefix_len] {
        let copied_id = new_id();
        tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,provider_state,error,history_copy) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1)", params![copied_id,id,message.role,message.content,message.status,message.created_at,message.provider_id,message.model_id,message.provider_state,message.error]).map_err(|e| e.to_string())?;
        tx.execute("INSERT INTO message_attachments(message_id,attachment_id,position) SELECT ?1,attachment_id,position FROM message_attachments WHERE message_id=?2", params![copied_id,message.id]).map_err(|e| e.to_string())?;
        super::tool_runs::copy(&tx, &message.id, &copied_id, &message.tool_runs)
            .map_err(|e| e.to_string())?;
        super::surfaces::copy(&tx, &message.id, &copied_id).map_err(|e| e.to_string())?;
        if let Some(mut web) = message.web.clone() {
            // The visible provenance is copied; the request was already charged
            // to its original message. Copied history never creates consumption.
            web.cost = crate::web::WebCost::default();
            save_message_web(&tx, &copied_id, &web).map_err(|e| e.to_string())?;
        }
    }
    if let Some(content) = edited_content {
        let edited_id = new_id();
        // Imported/future-dated history must still sort before the new turn.
        let time = now().max(history[end].created_at.clone());
        tx.execute(
            "INSERT INTO messages(id,conversation_id,role,content,status,created_at)
             VALUES (?1,?2,'user',?3,'complete',?4)",
            params![edited_id, id, content, time],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO message_attachments(message_id,attachment_id,position)
             SELECT ?1,attachment_id,position FROM message_attachments WHERE message_id=?2",
            params![edited_id, message_id],
        )
        .map_err(|e| e.to_string())?;
        super::surfaces::copy(&tx, message_id, &edited_id).map_err(|e| e.to_string())?;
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

#[cfg(test)]
#[path = "tests/conversations.rs"]
mod tests;
