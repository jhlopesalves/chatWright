//! Tool provenance is local message metadata, never provider history.
use crate::{
    db::{with_db, AppResult, Db},
    tools::{ToolCall, ToolResult, ToolRun, ToolRunStatus},
};
use rusqlite::{params, Connection, Row};
pub(super) const COLUMNS: &str = "id,call_id,tool_name,arguments_json,result_json,status,sequence,provider_request_id,started_at,finished_at,error";
pub(super) fn row(r: &Row<'_>) -> rusqlite::Result<ToolRun> {
    fn decode<T: serde::de::DeserializeOwned>(text: String) -> rusqlite::Result<T> {
        serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    }
    Ok(ToolRun {
        id: r.get(0)?,
        call_id: r.get(1)?,
        tool_name: r.get(2)?,
        arguments: decode(r.get(3)?)?,
        result: r.get::<_, Option<String>>(4)?.map(decode).transpose()?,
        status: decode(format!("\"{}\"", r.get::<_, String>(5)?))?,
        sequence: r.get(6)?,
        provider_request_id: r.get(7)?,
        started_at: r.get(8)?,
        finished_at: r.get(9)?,
        error: r.get(10)?,
    })
}
pub fn request_tool_run(
    db: &Db,
    message: &str,
    call: &ToolCall,
    sequence: usize,
    request_id: Option<&str>,
) -> AppResult<String> {
    let id = super::new_id();
    with_db(db, |c| {
        c.execute("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,status,sequence,provider_request_id,started_at) VALUES (?1,?2,?3,?4,?5,'requested',?6,?7,?8)",params![id,message,call.id,call.name,crate::tools::canonical_json(&call.arguments),sequence,request_id,super::now()])?;
        Ok(())
    })?;
    Ok(id)
}
pub fn update_tool_run(
    db: &Db,
    id: &str,
    status: ToolRunStatus,
    result: Option<&ToolResult>,
    error: Option<&str>,
) -> AppResult<()> {
    with_db(db, |c| {
        c.execute("UPDATE message_tool_runs SET status=?2,result_json=?3,finished_at=?4,error=?5 WHERE id=?1",params![id,status.as_str(),result.map(|r|crate::tools::canonical_json(&r.output)),if status==ToolRunStatus::Running { None } else { Some(super::now()) },error])?;
        Ok(())
    })
}
pub(super) fn copy(
    c: &Connection,
    source: &str,
    target: &str,
    runs: &[ToolRun],
) -> rusqlite::Result<()> {
    for run in runs {
        c.execute("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,result_json,status,sequence,provider_request_id,started_at,finished_at,error) SELECT ?1,?2,call_id,tool_name,arguments_json,result_json,status,sequence,provider_request_id,started_at,finished_at,error FROM message_tool_runs WHERE id=?3 AND message_id=?4",params![super::new_id(),target,run.id,source])?;
    }
    Ok(())
}
