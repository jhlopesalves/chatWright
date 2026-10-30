//! Persisted application and hosted-web settings.

use crate::db::{with_db, AppResult, Db};
use rusqlite::{params, OptionalExtension};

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

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
