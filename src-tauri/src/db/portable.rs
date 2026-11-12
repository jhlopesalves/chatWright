//! Versioned, bounded conversation interchange. No transport or settings access.
//!
//! V2 supports complete linear text snapshots. Position controls presentation;
//! predecessor identity and exact prefix equality reject competing continuations.
//! V1 timestamp unions are intentionally incompatible and are never inferred.

use super::{valid_provider, AppResult, Db};
use chrono::DateTime;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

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
    pub created_at: String,
    pub position: i64,
    #[serde(deserialize_with = "required_option")]
    pub predecessor_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
    pub provider_id: Option<String>,
    #[serde(deserialize_with = "required_option")]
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
    if value.len() > 64 || DateTime::parse_from_rfc3339(value).is_err() {
        return Err("Invalid RFC 3339 timestamp".into());
    }
    Ok(())
}

// Null is a value in the contract; omitting causal or route fields is an error.
fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer)
}

impl PortableConversation {
    pub fn validate(&self) -> AppResult<()> {
        if self.version != 2 {
            return Err("Unsupported portable conversation version; v2 requires explicit ordering and causality, v1 must not be reinterpreted".into());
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
        if self.messages.len() > MAX_MESSAGES {
            return Err("Invalid conversation bounds".into());
        }
        let mut ids = HashSet::new();
        let mut previous = None;
        for (index, message) in self.messages.iter().enumerate() {
            validate_id(&message.id)?;
            if !ids.insert(&message.id) {
                return Err(format!("Duplicate message identity: {}", message.id));
            }
            timestamp(&message.created_at)?;
            if message.position != index as i64 || message.predecessor_id.as_ref() != previous {
                return Err("Unresolved causal history: positions must form a contiguous chain with the exact predecessor identity".into());
            }
            previous = Some(&message.id);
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
        let envelope: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| "Invalid portable JSON")?;
        if envelope["version"].as_u64() != Some(2) {
            return Err("Unsupported portable version: v2 required; v1 timestamp unions cannot be upgraded automatically".into());
        }
        let value: Self = serde_json::from_slice(bytes).map_err(|_| "Invalid portable v2 JSON")?;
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
        for (local, remote) in self.messages.iter().zip(&other.messages) {
            if local != remote {
                return Err(format!("Conflict: competing continuations or divergent message at position {} ({} / {})", local.position, local.id, remote.id));
            }
        }
        let mut merged = if self.messages.len() >= other.messages.len() {
            self.clone()
        } else {
            other.clone()
        };
        // Activity metadata only; never used to order messages or choose a head.
        merged.updated_at = [&self.updated_at, &other.updated_at]
            .into_iter()
            .max_by_key(|value| {
                (
                    DateTime::parse_from_rfc3339(value).expect("validated timestamp"),
                    *value,
                )
            })
            .expect("two timestamps")
            .clone();
        merged.validate()?;
        Ok(merged)
    }
}

pub(crate) fn read(connection: &Connection, id: &str) -> AppResult<Option<PortableConversation>> {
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
         provenance NOT IN ('local','imported') OR status<>'complete' OR provider_state IS NOT NULL OR error IS NOT NULL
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
        return Err("Unsupported history: unresolved legacy provenance/causality, partial/error, provider state, accounting, attachments, web, tools or surfaces".into());
    }
    let mut conversation = connection.query_row(
        "SELECT id,title,provider_id,model_id,created_at,updated_at FROM conversations WHERE id=?1",
        [id], |r| Ok(PortableConversation {
            version: 2, id:r.get(0)?, title:r.get(1)?, provider_id:r.get(2)?,
            model_id:r.get(3)?, created_at:r.get(4)?, updated_at:r.get(5)?, messages:vec![],
        }),
    ).map_err(|e| e.to_string())?;
    let mut statement = connection
        .prepare(
            "SELECT id,role,content,status,created_at,provider_id,model_id,position,predecessor_id FROM messages
         WHERE conversation_id=?1 ORDER BY position LIMIT 257",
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
                position: r.get(7)?,
                predecessor_id: r.get(8)?,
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

/// Materialise only a compatible suffix under one transaction.
/// Existing identical messages retain all installation-local state. FTS triggers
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
        // history is acquired remotely and has no usage on this installation.
        transaction.execute(
            "INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,position,predecessor_id,provenance,usage_local)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'imported',0)",
            params![message.id,merged.id,message.role,message.content,message.status,message.created_at,message.provider_id,message.model_id,message.position,message.predecessor_id],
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
