//! Local full-text and literal conversation search.

use crate::db::{with_db, AppResult, Db};
use rusqlite::{params, Row};
use serde::Serialize;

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

#[cfg(test)]
#[path = "tests/search.rs"]
mod tests;
