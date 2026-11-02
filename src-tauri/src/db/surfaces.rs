//! Surface persistence is separate from execution provenance and validates on
//! both sides of SQLite. One run identity can create only one surface.
use super::{new_id, now, AppResult, Db};
use crate::{
    generation::RequestMode,
    surfaces::{SurfaceKind, SurfacePayload, MAX_SURFACE_BYTES, MAX_VISUALS},
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSurface {
    pub id: String,
    pub message_id: String,
    pub sequence: usize,
    pub created_at: String,
    #[serde(flatten)]
    pub content: SurfaceContent,
}
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum SurfaceContent {
    Valid(SurfacePayload),
    Invalid { kind: SurfaceKind, invalid: bool },
}
pub(super) const COLUMNS: &str =
    "id,message_id,kind,substr(payload_json,1,262145),sequence,created_at";
pub(super) fn row(row: &Row<'_>) -> rusqlite::Result<MessageSurface> {
    let kind: String = row.get(2)?;
    let kind = match kind.as_str() {
        "chart" => SurfaceKind::Chart,
        "diagram" => SurfaceKind::Diagram,
        "explainer" => SurfaceKind::Explainer,
        _ => SurfaceKind::LearningActivity,
    };
    let raw: String = row.get(3)?;
    let content = match SurfacePayload::parse(kind, &raw) {
        Ok(payload) => SurfaceContent::Valid(payload),
        Err(_) => SurfaceContent::Invalid {
            kind,
            invalid: true,
        },
    };
    Ok(MessageSurface {
        id: row.get(0)?,
        message_id: row.get(1)?,
        sequence: row.get(4)?,
        created_at: row.get(5)?,
        content,
    })
}
/// Validate and atomically create a surface, or return the identical surface
/// already created by this authorised run. Limits are checked under the DB lock.
pub fn create_surface(
    db: &Db,
    message_id: &str,
    run_id: &str,
    payload: &SurfacePayload,
) -> AppResult<String> {
    let kind = payload.kind();
    payload.validate()?;
    let raw = payload.json();
    // Never make the caller's construction of a typed struct a validation bypass.
    SurfacePayload::parse(kind, &raw)?;
    if raw.len() > MAX_SURFACE_BYTES {
        return Err("This surface is too large.".into());
    }
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let authorised: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM message_tool_runs r JOIN messages m ON m.id=r.message_id WHERE r.id=?1 AND r.message_id=?2 AND r.tool_name=?3 AND m.role='assistant' AND r.status IN ('requested','running','complete'))",
        params![run_id,message_id,kind.tool()], |r| r.get(0),
    ).map_err(|e|e.to_string())?;
    if !authorised {
        return Err("This surface is not associated with an active tool request.".into());
    }
    if let Some((id, old_kind, old_raw)) = tx
        .query_row(
            "SELECT id,kind,payload_json FROM message_surfaces WHERE tool_run_id=?1",
            [run_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
    {
        if old_kind != kind.as_str() || old_raw != raw {
            return Err("This tool request already produced a different surface.".into());
        }
        return Ok(id);
    }
    let (count, visuals): (usize, usize) = tx.query_row(
        "SELECT count(*),coalesce(sum(kind IN ('chart','diagram','explainer')),0) FROM message_surfaces WHERE message_id=?1",
        [message_id], |r| Ok((r.get(0)?,r.get(1)?)),
    ).map_err(|e| e.to_string())?;
    if count >= 8 {
        return Err("This response has reached its activity/surface limit.".into());
    }
    if kind != SurfaceKind::LearningActivity && visuals >= MAX_VISUALS {
        return Err("A response can contain at most three visual surfaces (charts, diagrams or explainers).".into());
    }
    let id = new_id();
    tx.execute("INSERT INTO message_surfaces(id,message_id,kind,payload_json,sequence,tool_run_id,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)", params![id,message_id,kind.as_str(),raw,count,run_id,now()]).map_err(|e|e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}
/// Activity continuation may refer only to a valid assistant surface in this chat.
pub fn validate_activity_source(db: &Db, conversation: &str, surface: &str) -> AppResult<()> {
    let c = db.lock().map_err(|_| "Database lock failed")?;
    let raw: String = c.query_row("SELECT s.payload_json FROM message_surfaces s JOIN messages m ON m.id=s.message_id WHERE s.id=?1 AND m.conversation_id=?2 AND m.role='assistant' AND s.kind='learning_activity'", params![surface, conversation], |r|r.get(0)).map_err(|_| "This learning activity is no longer available.")?;
    SurfacePayload::parse(SurfaceKind::LearningActivity, &raw)?;
    Ok(())
}
pub(super) fn save_modes(
    c: &Connection,
    message: &str,
    modes: &[RequestMode],
    activity_response: bool,
) -> AppResult<()> {
    if modes.len() > 2
        || (activity_response && modes != [RequestMode::Study])
        || (modes.len() == 2 && modes[0] == modes[1])
    {
        return Err("Invalid request mode selection.".into());
    }
    for mode in modes {
        c.execute("INSERT INTO message_request_modes(message_id,mode,activity_response) VALUES (?1,?2,?3)", params![message,mode.as_str(),activity_response]).map_err(|e|e.to_string())?;
    }
    Ok(())
}
pub(super) fn copy(c: &Connection, source: &str, target: &str) -> rusqlite::Result<()> {
    c.execute("INSERT INTO message_request_modes(message_id,mode,activity_response) SELECT ?1,mode,activity_response FROM message_request_modes WHERE message_id=?2", params![target,source])?;
    let mut stmt =
        c.prepare("SELECT id FROM message_surfaces WHERE message_id=?1 ORDER BY sequence")?;
    let ids = stmt
        .query_map([source], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for id in ids {
        // The provenance copy has already allocated new run IDs. Match by the
        // stable per-message sequence rather than retaining authority to a source run.
        c.execute("INSERT INTO message_surfaces(id,message_id,kind,payload_json,sequence,tool_run_id,created_at) SELECT ?1,?2,s.kind,s.payload_json,s.sequence,(SELECT copied.id FROM message_tool_runs original JOIN message_tool_runs copied ON copied.sequence=original.sequence AND copied.message_id=?2 WHERE original.id=s.tool_run_id),s.created_at FROM message_surfaces s WHERE s.id=?3", params![new_id(),target,id])?;
    }
    Ok(())
}
