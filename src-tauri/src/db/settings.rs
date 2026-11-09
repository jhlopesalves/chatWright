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

/// Convenience state must never change acknowledgement of a saved conversation.
pub fn remember_quick_route(db: &Db, conversation: &super::Conversation) {
    if conversation.assistant_id.is_none() {
        if let Err(error) = set_setting(
            db,
            "quick_chat_route",
            &format!("{}\n{}", conversation.provider_id, conversation.model_id),
        ) {
            eprintln!("Could not remember quick chat route: {error}");
        }
    }
}

/// One Settings Save: validate first, then persist all SQLite preferences and
/// supplied credentials in one transaction. None leaves a credential unchanged;
/// an explicitly empty credential clears it.
pub fn save_settings(
    db: &Db,
    personal_instructions: &str,
    monthly_budget: Option<f64>,
    openrouter_key: Option<&str>,
    openai_key: Option<&str>,
    web: &crate::web::WebSettings,
) -> AppResult<()> {
    if monthly_budget.is_some_and(|value| !value.is_finite() || value < 0.0) {
        return Err("Monthly budget must be a non-negative number".into());
    }
    web.validate()?;
    let mut values = vec![
        ("personal_instructions", personal_instructions.to_owned()),
        (
            "monthly_budget",
            monthly_budget.map(|v| v.to_string()).unwrap_or_default(),
        ),
    ];
    for (name, key) in [
        ("openrouter_api_key", openrouter_key),
        ("openai_api_key", openai_key),
    ] {
        if let Some(key) = key {
            values.push((name, key.trim().to_owned()));
        }
    }
    values.extend([
        (
            "openrouter_search_engine",
            web.openrouter_search_engine.clone(),
        ),
        ("max_web_tool_calls", web.max_tool_calls.to_string()),
    ]);
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    for (provider, supplied) in [("openrouter", openrouter_key), ("openai", openai_key)] {
        if let Some(supplied) = supplied {
            let previous: Option<String> = tx
                .query_row(
                    "SELECT value FROM settings WHERE key=?1",
                    [format!("{provider}_api_key")],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if previous.as_deref().unwrap_or_default().trim() != supplied.trim() {
                // Persist invalidation with the credential, keeping cached rows
                // usable. A new epoch also rejects an older in-flight refresh,
                // including a change away from and back to the same credential.
                tx.execute(
                    "INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![format!("{provider}_catalogue_epoch"), super::new_id()],
                ).map_err(|e| e.to_string())?;
            }
        }
    }
    for (key, value) in values {
        tx.execute("INSERT INTO settings(key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key,value]).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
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

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
