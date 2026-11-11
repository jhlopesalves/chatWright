//! Message persistence, bounded history hydration and web provenance.

use crate::db::conversations::{conversation_row, CONVERSATION_COLUMNS};
use crate::db::{new_id, now, with_db, AppResult, Conversation, Db};
use rusqlite::OptionalExtension;
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
    /// Conversation-local presentation order; -1 exists only on unsaved drafts.
    pub position: i64,
    /// Previous persisted record, including failed attempts; not provider wire state.
    pub predecessor_id: Option<String>,
    /// Acquisition on this installation, independent of the generating route.
    pub provenance: String,
    /// Whether this installation owns the response's usage accounting.
    pub usage_local: bool,
    pub tool_runs: Vec<crate::tools::ToolRun>,
    pub request_modes: Vec<crate::generation::RequestMode>,
    pub study_response: bool,
    pub surfaces: Vec<super::MessageSurface>,
    pub web: Option<crate::web::WebResult>,
    /// Request-only structured content; never stored or returned to the webview.
    #[serde(skip_serializing)]
    pub input_content: Option<serde_json::Value>,
    #[serde(skip_serializing)]
    pub provider_state: Option<String>,
}

pub(super) fn message_row(row: &Row<'_>) -> rusqlite::Result<Message> {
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
        position: row.get(24)?,
        predecessor_id: row.get(25)?,
        provenance: row.get(26)?,
        usage_local: row.get(27)?,
        web: None,
        tool_runs: Vec::new(),
        request_modes: Vec::new(),
        study_response: false,
        surfaces: Vec::new(),
        input_content: None,
        pricing_snapshot: row
            .get::<_, Option<String>>(22)?
            .and_then(|text| serde_json::from_str(&text).ok()),
    })
}
pub(super) const MESSAGE_COLUMNS: &str = "id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cost_usd,request_id,error,provider_state,cached_input_tokens,cache_write_input_tokens,total_tokens,service_tier,reported_cost_usd,estimated_cost_usd,cost_source,pricing_snapshot,history_copy,position,predecessor_id,provenance,usage_local";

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
        position: -1,
        predecessor_id: None,
        provenance: "local".into(),
        usage_local: true,
        web: None,
        tool_runs: Vec::new(),
        request_modes: Vec::new(),
        study_response: false,
        surfaces: Vec::new(),
        input_content: None,
    }
}

#[cfg(test)]
pub fn insert_user_message(
    db: &Db,
    conversation_id: &str,
    content: &str,
    ids: &[String],
) -> AppResult<Message> {
    insert_user_request(db, conversation_id, content, ids, &[], false)
}

#[cfg(test)]
pub fn insert_user_request(
    db: &Db,
    conversation_id: &str,
    content: &str,
    ids: &[String],
    modes: &[crate::generation::RequestMode],
    study_response: bool,
) -> AppResult<Message> {
    if content.trim().is_empty() && ids.is_empty() {
        return Err("Message is empty".into());
    }
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let id = new_id();
    tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES (?1,?2,'user',?3,'complete',?4)", params![id,conversation_id,content,now()]).map_err(|e| e.to_string())?;
    crate::attachments::link(&tx, &id, ids)?;
    super::surfaces::save_modes(&tx, &id, modes, study_response)?;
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
    message.request_modes = modes.to_vec();
    message.study_response = study_response;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(message)
}

pub struct NewUserTurn<'a> {
    pub content: &'a str,
    pub attachment_ids: &'a [String],
    pub modes: &'a [crate::generation::RequestMode],
    pub study_response: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedTurn {
    pub user: Option<Message>,
    pub assistant: Message,
}

/// Accept a fully prepared turn atomically. None retries the saved user turn;
/// provider execution is deliberately outside this transaction.
pub fn accept_generation_turn(
    db: &Db,
    conversation: &Conversation,
    turn: Option<NewUserTurn<'_>>,
    expected_head: Option<&str>,
    check_cancelled: impl Fn() -> AppResult<()>,
) -> AppResult<AcceptedTurn> {
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    check_cancelled()?;
    let head: Option<String> = tx
        .query_row(
            "SELECT id FROM messages WHERE conversation_id=?1 ORDER BY position DESC LIMIT 1",
            [&conversation.id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if head.as_deref() != expected_head {
        return Err(
            "Conversation history changed during preparation; retry from the current history"
                .into(),
        );
    }
    let time = now();
    let user = if let Some(turn) = turn {
        if turn.content.trim().is_empty() && turn.attachment_ids.is_empty() {
            return Err("Message is empty".into());
        }
        let id = new_id();
        tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES (?1,?2,'user',?3,'complete',?4)", params![id,conversation.id,turn.content.trim(),time]).map_err(|e| e.to_string())?;
        crate::attachments::link(&tx, &id, turn.attachment_ids)?;
        super::surfaces::save_modes(&tx, &id, turn.modes, turn.study_response)?;
        let title = if turn.content.trim().is_empty() {
            "Attached files".into()
        } else {
            turn.content
                .trim()
                .chars()
                .take(56)
                .collect::<String>()
                .replace('\n', " ")
        };
        tx.execute("UPDATE conversations SET title=?2 WHERE id=?1 AND title='New conversation' AND NOT EXISTS(SELECT 1 FROM messages WHERE conversation_id=?1 AND role='user' AND id<>?3)", params![conversation.id,title,id]).map_err(|e| e.to_string())?;
        let mut message = tx
            .query_row(
                &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id=?1"),
                [&id],
                message_row,
            )
            .map_err(|e| e.to_string())?;
        message.attachments =
            crate::attachments::message_attachments(&tx, &id).map_err(|e| e.to_string())?;
        message.request_modes = turn.modes.to_vec();
        message.study_response = turn.study_response;
        Some(message)
    } else {
        let has_user: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE conversation_id=?1 AND role='user')",
                [&conversation.id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !has_user {
            return Err("No user message to retry".into());
        }
        None
    };
    let id = new_id();
    tx.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id) VALUES (?1,?2,'assistant','','partial',?3,?4,?5)", params![id,conversation.id,time,conversation.provider_id,conversation.model_id]).map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE conversations SET updated_at=?2 WHERE id=?1",
        params![conversation.id, time],
    )
    .map_err(|e| e.to_string())?;
    let assistant = tx
        .query_row(
            &format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE id=?1"),
            [&id],
            message_row,
        )
        .map_err(|e| e.to_string())?;
    check_cancelled()?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(AcceptedTurn { user, assistant })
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
    pub history_input: Vec<super::HistoryInput>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePageInput {
    pub before: Option<String>,
    pub after: Option<String>,
    pub around: Option<String>,
    pub limit: Option<u32>,
}

/// Nine SELECTs for a non-empty UI selection, for one result,
/// or a UI window. Reuse the bounded ID subquery for each relation, avoiding
/// parameter limits and join multiplication. SQL fragments are internal only.
fn load_selection(
    c: &Connection,
    selected: &str,
    bindings: &[&dyn rusqlite::ToSql],
    window: bool,
    generation: bool,
) -> rusqlite::Result<MessagePage> {
    use crate::web::{Citation, WebActivity, WebSource};
    let boundaries = if window {
        format!("EXISTS(SELECT 1 FROM messages b WHERE b.conversation_id=?1 AND b.position<(SELECT position FROM messages WHERE id IN ({selected}) ORDER BY position LIMIT 1)),
            EXISTS(SELECT 1 FROM messages b WHERE b.conversation_id=?1 AND b.position>(SELECT position FROM messages WHERE id IN ({selected}) ORDER BY position DESC LIMIT 1))")
    } else {
        "0,0".into()
    };
    // Preserve the Message interface used by both adapters, without reading or
    // parsing UI accounting snapshots. NULL aliases preserve message_row column
    // order without fetching those stored values. Generation needs provenance/state only.
    let columns = if generation {
        "id,conversation_id,role,content,status,created_at,provider_id,model_id,
         NULL AS prompt_tokens,NULL AS completion_tokens,NULL AS reasoning_tokens,
         NULL AS cost_usd,NULL AS request_id,NULL AS error,provider_state,
         NULL AS cached_input_tokens,NULL AS cache_write_input_tokens,NULL AS total_tokens,
         NULL AS service_tier,NULL AS reported_cost_usd,NULL AS estimated_cost_usd,
         NULL AS cost_source,NULL AS pricing_snapshot,history_copy,position,predecessor_id,provenance,usage_local"
    } else {
        MESSAGE_COLUMNS
    };
    let mut stmt = c.prepare(&format!(
        "SELECT {columns},{boundaries} FROM messages WHERE id IN ({selected}) ORDER BY position"
    ))?;
    let mut has_more_before = false;
    let mut has_more_after = false;
    let mut rows = stmt.query(bindings)?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next()? {
        has_more_before = row.get(28)?;
        has_more_after = row.get(29)?;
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
    if !generation {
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
        let mut stmt = c.prepare(&format!("SELECT {},message_id FROM message_tool_runs WHERE message_id IN ({selected}) ORDER BY message_id,sequence",super::tool_runs::COLUMNS))?;
        for row in stmt.query_map(bindings, |r| {
            Ok((r.get::<_, String>(11)?, super::tool_runs::row(r)?))
        })? {
            let (key, run) = row?;
            messages[indices[&key]].tool_runs.push(run);
        }
    }
    let mut stmt = c.prepare(&format!("SELECT message_id,mode,activity_response FROM message_request_modes WHERE message_id IN ({selected}) ORDER BY message_id,mode"))?;
    for row in stmt.query_map(bindings, |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, bool>(2)?,
        ))
    })? {
        let (key, mode, activity) = row?;
        if let Some(mode) = match mode.as_str() {
            "study" => Some(crate::generation::RequestMode::Study),
            "visual" => Some(crate::generation::RequestMode::Visual),
            _ => None,
        } {
            messages[indices[&key]].request_modes.push(mode);
            messages[indices[&key]].study_response |=
                activity && mode == crate::generation::RequestMode::Study;
        }
    }
    let mut stmt = c.prepare(&format!("SELECT {} FROM message_surfaces WHERE message_id IN ({selected}) ORDER BY message_id,sequence",super::surfaces::COLUMNS))?;
    for row in stmt.query_map(bindings, super::surfaces::row)? {
        let surface = row?;
        // The tool loop's total call bound also bounds rendered surfaces. Keep
        // corrupted/imported rows from expanding a history page without bound.
        let items = &mut messages[indices[&surface.message_id]].surfaces;
        if items.len() < 8 {
            items.push(surface);
        }
    }
    page.messages = messages;
    Ok(page)
}

pub(super) fn load_messages(
    c: &Connection,
    scope: &str,
    id: &str,
) -> rusqlite::Result<Vec<Message>> {
    Ok(load_selection(
        c,
        &format!("SELECT id FROM messages WHERE {scope}=?1"),
        &[&id],
        false,
        false,
    )?
    .messages)
}

/// Cursors retain the existing message-ID contract. Resolve their immutable
/// position inside the same locked read, including branch copies.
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
    let key = "(SELECT position FROM messages WHERE conversation_id=?1 AND id=?2)";
    let selected = if input.around.is_some() {
        format!("SELECT id FROM (SELECT id FROM messages WHERE conversation_id=?1 AND position<{key} ORDER BY position DESC LIMIT (?3-1)/2)
            UNION ALL SELECT id FROM messages WHERE conversation_id=?1 AND id=?2
            UNION ALL SELECT id FROM (SELECT id FROM messages WHERE conversation_id=?1 AND position>{key} ORDER BY position LIMIT ?3-1-(?3-1)/2)")
    } else if input.after.is_some() {
        format!("SELECT id FROM messages WHERE conversation_id=?1 AND position>{key} ORDER BY position LIMIT ?3")
    } else {
        let condition = if input.before.is_some() {
            format!("AND position<{key}")
        } else {
            "AND (?2 IS NULL)".into()
        };
        format!("SELECT id FROM messages WHERE conversation_id=?1 {condition} ORDER BY position DESC LIMIT ?3")
    };
    let page = with_db(db, |c| {
        load_selection(
            c,
            &selected,
            &[&conversation_id, &anchor, &limit],
            true,
            false,
        )
    })?;
    if page.messages.is_empty() && input.around.is_some() {
        return Err("The matching message no longer exists in this conversation".into());
    }
    Ok(page)
}

pub fn list_messages(db: &Db, conversation_id: &str) -> AppResult<Vec<Message>> {
    with_db(db, |c| load_messages(c, "conversation_id", conversation_id))
}

/// Complete replay history in four SELECTs: messages, attachment references,
/// request modes and validated native surfaces. Web citations/activity, tool-run
/// diagnostics and accounting snapshots are presentation/provenance records;
/// neither adapter uses them to construct historical input. Provider wire state
/// remains intact (including encrypted reasoning and its hosted-Web envelope).
pub fn generation_history(db: &Db, conversation_id: &str) -> AppResult<Vec<Message>> {
    with_db(db, |c| {
        Ok(load_selection(
            c,
            "SELECT id FROM messages WHERE conversation_id=?1",
            &[&conversation_id],
            false,
            true,
        )?
        .messages)
    })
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

#[cfg(test)]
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
pub(super) fn save_message_web(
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
    let updated = tx.execute("UPDATE messages SET content=?2,status=?3,model_id=COALESCE(?4,model_id),prompt_tokens=?5,completion_tokens=?6,reasoning_tokens=?7,cost_usd=?8,request_id=?9,error=?10,provider_state=?11,cached_input_tokens=?12,cache_write_input_tokens=?13,total_tokens=?14,service_tier=?15,reported_cost_usd=?16,estimated_cost_usd=?17,cost_source=?18,pricing_snapshot=?19,accounting_incomplete=?20 WHERE id=?1",
        params![id,outcome.content,outcome.status,outcome.model,outcome.prompt_tokens,outcome.completion_tokens,outcome.reasoning_tokens,outcome.cost_usd,outcome.request_id,outcome.error,outcome.provider_state,
            accounting.and_then(|a| a.cached_input_tokens),accounting.and_then(|a| a.cache_write_input_tokens),accounting.and_then(|a| a.total_tokens),
            accounting.and_then(|a| a.service_tier.as_deref()),accounting.and_then(|a| a.reported_cost_usd),accounting.and_then(|a| a.estimated_cost_usd),
            accounting.and_then(|a| a.cost_source.as_deref()),pricing_snapshot,accounting.and_then(|a|a.pricing_snapshot.as_ref()).is_some_and(|s|s["incomplete"]==true)]).map_err(|e| e.to_string())?;
    if updated != 1 {
        return Err("Assistant message no longer exists".into());
    }
    if let Some(web) = outcome.web {
        save_message_web(&tx, id, web).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "tests/messages.rs"]
mod tests;
