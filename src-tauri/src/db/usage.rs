//! Usage aggregation with explicit calendar bounds and cost provenance.

use crate::db::{with_db, AppResult, Db};
use rusqlite::params;
use serde::Serialize;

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
    pub by_model: Vec<super::ModelUsage>,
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
                SUM(CASE WHEN m.cost_source IS NULL OR m.accounting_incomplete=1 OR ((w.enabled=1 OR w.used=1) AND w.unknown_cost=1 AND w.included_in_reported_total=0) THEN 1 ELSE 0 END),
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
#[path = "tests/usage.rs"]
mod tests;
