//! Versioned, bounded conversation interchange. No transport or settings access.
//!
//! V1 deliberately supports immutable metadata and append-only, completed text.
//! Unique canonical UTC timestamps preserve the existing `(created_at,rowid)`
//! history ordering without changing the schema or rewriting existing rows.

use super::{valid_provider, AppResult, Db};
use chrono::{DateTime, SecondsFormat};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub(crate) const MAX_BYTES: usize = 262_144;
const MAX_MESSAGES: usize = 256;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PortableConversation {
    pub version: u32,
    pub id: String,
    pub title: String,
    pub provider_id: String,
    pub model_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub messages: Vec<PortableMessage>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct PortableMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub status: String,
    /// Also the ordering key. Equal instants with distinct IDs are unsupported.
    pub created_at: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
}

pub(crate) fn validate_id(id: &str) -> AppResult<()> {
    if uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id) {
        Ok(())
    } else {
        Err("Expected a canonical UUID identity".into())
    }
}

fn timestamp(value: &str) -> AppResult<()> {
    let parsed = DateTime::parse_from_rfc3339(value).map_err(|_| "Invalid timestamp")?;
    if parsed.offset().local_minus_utc() != 0
        || parsed.to_rfc3339_opts(SecondsFormat::Nanos, true) != value
        || value.len() != 30
    {
        return Err("V1 requires canonical UTC timestamps with nine fractional digits".into());
    }
    Ok(())
}

impl PortableConversation {
    pub fn validate(&self) -> AppResult<()> {
        if self.version != 1 {
            return Err("Unsupported portable conversation version".into());
        }
        validate_id(&self.id)?;
        if self.title.trim().is_empty() || self.title.len() > 1024 {
            return Err("Invalid conversation title".into());
        }
        if !valid_provider(&self.provider_id)
            || self.model_id.trim().is_empty()
            || self.model_id.len() > 256
        {
            return Err("Invalid conversation route".into());
        }
        timestamp(&self.created_at)?;
        timestamp(&self.updated_at)?;
        if self.updated_at < self.created_at || self.messages.len() > MAX_MESSAGES {
            return Err("Invalid conversation bounds".into());
        }
        let mut ids = HashSet::new();
        let mut previous = None;
        for message in &self.messages {
            validate_id(&message.id)?;
            if !ids.insert(&message.id) {
                return Err(format!("Duplicate message identity: {}", message.id));
            }
            timestamp(&message.created_at)?;
            if message.created_at < self.created_at
                || message.created_at > self.updated_at
                || previous.is_some_and(|time| time >= &message.created_at)
            {
                return Err("Messages must have strictly increasing, bounded timestamps; ties are unsupported".into());
            }
            previous = Some(&message.created_at);
            if !matches!(message.role.as_str(), "user" | "assistant")
                || message.status != "complete"
                || message.content.trim().is_empty()
                || message.content.len() > 65_536
            {
                return Err("Only non-empty completed user/assistant text is supported".into());
            }
            match (&message.provider_id, &message.model_id) {
                (None, None) if message.role == "user" => {}
                (Some(provider), Some(model))
                    if message.role == "assistant"
                        && valid_provider(provider)
                        && !model.trim().is_empty()
                        && model.len() <= 256 => {}
                _ => return Err("Invalid message route".into()),
            }
        }
        if serde_json::to_vec(self).map_err(|e| e.to_string())?.len() > MAX_BYTES {
            return Err("Portable conversation exceeds 256 KiB; nothing was truncated".into());
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> AppResult<Self> {
        if bytes.len() > MAX_BYTES {
            return Err("Portable payload exceeds 256 KiB".into());
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| "Invalid portable JSON")?;
        value.validate()?;
        Ok(value)
    }

    /// No winner is selected for changed metadata or same-ID message contents.
    /// updated_at is only a monotonic activity bound, never a conflict resolver.
    pub fn merge(&self, other: &Self) -> AppResult<Self> {
        self.validate()?;
        other.validate()?;
        if self.id != other.id
            || self.title != other.title
            || self.provider_id != other.provider_id
            || self.model_id != other.model_id
            || self.created_at != other.created_at
        {
            return Err("Conflict: conversation identity or immutable metadata differs".into());
        }
        let mut by_id: BTreeMap<_, _> = self.messages.iter().map(|m| (&m.id, m)).collect();
        for message in &other.messages {
            if by_id
                .get(&message.id)
                .is_some_and(|existing| *existing != message)
            {
                return Err(format!("Conflict: divergent message {}", message.id));
            }
            by_id.insert(&message.id, message);
        }
        let mut merged = self.clone();
        merged.messages = by_id.into_values().cloned().collect();
        merged
            .messages
            .sort_by(|a, b| a.created_at.cmp(&b.created_at));
        merged.updated_at = self.updated_at.clone().max(other.updated_at.clone());
        merged.validate()?;
        Ok(merged)
    }
}

fn read(connection: &Connection, id: &str) -> AppResult<Option<PortableConversation>> {
    let supported: Option<bool> = connection
        .query_row(
            "SELECT assistant_id IS NULL AND folder_id IS NULL AND pinned=0 AND archived=0
         AND generation_settings='{}' AND web_mode='off'
         AND branched_from_conversation_id IS NULL AND branched_from_message_id IS NULL
         FROM conversations WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match supported {
        None => return Ok(None),
        Some(false) => return Err("Unsupported conversation: assistant/folder/branch, custom settings, web mode, pin or archive".into()),
        Some(true) => {}
    }
    // Check raw columns before projection: unsupported content must not disappear
    // through hydration defaults or a convenient serializer.
    let unsupported: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages m WHERE conversation_id=?1 AND (
         status<>'complete' OR provider_state IS NOT NULL OR error IS NOT NULL
         OR prompt_tokens IS NOT NULL OR completion_tokens IS NOT NULL OR reasoning_tokens IS NOT NULL
         OR cost_usd IS NOT NULL OR request_id IS NOT NULL OR cached_input_tokens IS NOT NULL
         OR cache_write_input_tokens IS NOT NULL OR total_tokens IS NOT NULL OR service_tier IS NOT NULL
         OR reported_cost_usd IS NOT NULL OR estimated_cost_usd IS NOT NULL OR cost_source IS NOT NULL
         OR pricing_snapshot IS NOT NULL OR accounting_incomplete<>0
         OR EXISTS(SELECT 1 FROM message_attachments WHERE message_id=m.id)
         OR EXISTS(SELECT 1 FROM message_web WHERE message_id=m.id)
         OR EXISTS(SELECT 1 FROM message_tool_runs WHERE message_id=m.id)
         OR EXISTS(SELECT 1 FROM message_request_modes WHERE message_id=m.id)
         OR EXISTS(SELECT 1 FROM message_surfaces WHERE message_id=m.id)))", [id], |r| r.get(0),
    ).map_err(|e| e.to_string())?;
    if unsupported {
        return Err("Unsupported history: partial/error, provider state, accounting, attachments, web, tools or surfaces".into());
    }
    let mut conversation = connection.query_row(
        "SELECT id,title,provider_id,model_id,created_at,updated_at FROM conversations WHERE id=?1",
        [id], |r| Ok(PortableConversation {
            version: 1, id:r.get(0)?, title:r.get(1)?, provider_id:r.get(2)?,
            model_id:r.get(3)?, created_at:r.get(4)?, updated_at:r.get(5)?, messages:vec![],
        }),
    ).map_err(|e| e.to_string())?;
    let mut statement = connection
        .prepare(
            "SELECT id,role,content,status,created_at,provider_id,model_id FROM messages
         WHERE conversation_id=?1 ORDER BY created_at,rowid LIMIT 257",
        )
        .map_err(|e| e.to_string())?;
    conversation.messages = statement
        .query_map([id], |r| {
            Ok(PortableMessage {
                id: r.get(0)?,
                role: r.get(1)?,
                content: r.get(2)?,
                status: r.get(3)?,
                created_at: r.get(4)?,
                provider_id: r.get(5)?,
                model_id: r.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())?;
    conversation.validate()?;
    Ok(Some(conversation))
}

pub(crate) fn export(db: &Db, id: &str) -> AppResult<Option<PortableConversation>> {
    validate_id(id)?;
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let transaction = connection.transaction().map_err(|e| e.to_string())?;
    let result = read(&transaction, id)?;
    transaction.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

/// Materialise only missing rows in the existing schema, under one transaction.
/// Existing identical messages retain rowids and all local state. FTS triggers
/// run normally; no foreign keys or triggers are disabled for interchange.
pub(crate) fn apply(db: &Db, incoming: &PortableConversation) -> AppResult<PortableConversation> {
    incoming.validate()?;
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let transaction = connection.transaction().map_err(|e| e.to_string())?;
    let existing = read(&transaction, &incoming.id)?;
    let merged = match &existing {
        Some(local) => local.merge(incoming)?,
        None => incoming.clone(),
    };
    if existing.is_none() {
        transaction
            .execute(
                "INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
                params![
                    merged.id,
                    merged.title,
                    merged.provider_id,
                    merged.model_id,
                    merged.created_at,
                    merged.updated_at
                ],
            )
            .map_err(|e| e.to_string())?;
    }
    for message in &merged.messages {
        if existing
            .as_ref()
            .is_some_and(|local| local.messages.iter().any(|m| m.id == message.id))
        {
            continue;
        }
        // Plain INSERT deliberately rejects global message-ID collisions. Imported
        // history is non-billable, using the schema's existing history_copy flag.
        transaction.execute(
            "INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,history_copy)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,1)",
            params![message.id,merged.id,message.role,message.content,message.status,message.created_at,message.provider_id,message.model_id],
        ).map_err(|e| format!("Import rejected; transaction rolled back: {e}"))?;
    }
    if existing
        .as_ref()
        .is_some_and(|local| local.updated_at != merged.updated_at)
    {
        transaction
            .execute(
                "UPDATE conversations SET updated_at=?2 WHERE id=?1",
                params![merged.id, merged.updated_at],
            )
            .map_err(|e| e.to_string())?;
    }
    let violations: i64 = transaction
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    if violations != 0 {
        return Err("Import rejected: foreign-key integrity check failed".into());
    }
    transaction.commit().map_err(|e| e.to_string())?;
    Ok(merged)
}

#[cfg(test)]
#[path = "tests/portable.rs"]
mod tests;
