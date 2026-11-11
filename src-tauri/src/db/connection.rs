//! SQLite connection setup and the existing ordered migrations.

use chrono::Utc;
use rusqlite::Connection;
use std::{path::Path, sync::Mutex};
use uuid::Uuid;

pub type Db = Mutex<Connection>;
pub type AppResult<T> = Result<T, String>;

pub fn now() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn valid_provider(id: &str) -> bool {
    matches!(id, "openrouter" | "openai")
}

pub fn open(path: &Path) -> AppResult<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut connection = Connection::open(path).map_err(|e| e.to_string())?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
        .map_err(|e| e.to_string())?;
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if version < 1 {
        connection
            .execute_batch(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/001_initial.sql"
            )))
            .map_err(|e| e.to_string())?;
        connection
            .pragma_update(None, "user_version", 1)
            .map_err(|e| e.to_string())?;
    }
    if version < 2 {
        connection
            .execute_batch(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/002_model_reasoning.sql"
            )))
            .map_err(|e| e.to_string())?;
        connection
            .pragma_update(None, "user_version", 2)
            .map_err(|e| e.to_string())?;
    }
    if version < 3 {
        connection
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| e.to_string())?;
        let migration = connection.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/003_providers.sql"
        )));
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| e.to_string())?;
        migration.map_err(|e| e.to_string())?;
        let violations: i64 = connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Provider migration left invalid foreign keys".into());
        }
        connection
            .pragma_update(None, "user_version", 3)
            .map_err(|e| e.to_string())?;
    }
    if version < 4 {
        // SQLite cannot alter an existing foreign-key action. Rebuild under one
        // transaction while foreign-key enforcement is temporarily disabled.
        connection
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| e.to_string())?;
        let migration = connection.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/004_preserve_assistant_chats.sql"
        )));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        connection
            .execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(|e| e.to_string())?;
        migration.map_err(|e| e.to_string())?;
        let violations: i64 = connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Assistant migration left invalid foreign keys".into());
        }
    }
    if version < 5 {
        connection
            .execute_batch(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/005_model_intelligence.sql"
            )))
            .map_err(|e| e.to_string())?;
    }
    if version < 6 {
        connection
            .execute_batch(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/006_attachments_and_branches.sql"
            )))
            .map_err(|e| e.to_string())?;
    }
    if version < 7 {
        let migration = connection.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/007_web_access.sql"
        )));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    if version < 8 {
        let migration = connection.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/008_search.sql"
        )));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    if version < 9 {
        migrate_attachment_extractions(&mut connection)?;
    }
    if version < 10 {
        let migration =
            connection.execute_batch(include_str!("../../migrations/010_tool_runs.sql"));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    if version < 11 {
        let migration =
            connection.execute_batch(include_str!("../../migrations/011_request_surfaces.sql"));
        if migration.is_err() {
            let _ = connection.execute_batch("ROLLBACK;");
        }
        migration.map_err(|e| e.to_string())?;
    }
    if version < 12 {
        let transaction = connection.transaction().map_err(|e| e.to_string())?;
        transaction
            .execute_batch(include_str!("../../migrations/012_explainers.sql"))
            .map_err(|e| e.to_string())?;
        let violations: i64 = transaction
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Explainer migration left invalid foreign keys".into());
        }
        transaction.commit().map_err(|e| e.to_string())?;
    }
    if version < 13 {
        migrate_message_identity(&mut connection)?;
    }
    Ok(Mutex::new(connection))
}

/// Backfill ordering without rebuilding messages or disabling its dependencies.
/// The schema version and all new metadata roll back together on any failure.
pub(super) fn migrate_message_identity(connection: &mut Connection) -> AppResult<()> {
    let transaction = connection.transaction().map_err(|e| e.to_string())?;
    transaction
        .execute_batch(include_str!("../../migrations/013_message_identity.sql"))
        .map_err(|e| e.to_string())?;
    let violations: i64 = transaction
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    if violations != 0 {
        return Err("Message identity migration left invalid foreign keys".into());
    }
    transaction.commit().map_err(|e| e.to_string())
}

/// Keep the attachment rebuild and its integrity check in the same transaction.
/// Enforcement must be restored outside the transaction, including after errors.
pub(super) fn migrate_attachment_extractions(connection: &mut Connection) -> AppResult<()> {
    connection
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|e| e.to_string())?;
    let migration = (|| {
        let transaction = connection.transaction().map_err(|e| e.to_string())?;
        transaction
            .execute_batch(include_str!(
                "../../migrations/009_attachment_extractions.sql"
            ))
            .map_err(|e| e.to_string())?;
        let violations: i64 = transaction
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if violations != 0 {
            return Err("Attachment migration left invalid foreign keys".into());
        }
        transaction.commit().map_err(|e| e.to_string())
    })();
    // A failed transaction is dropped (and rolled back) before restoring enforcement.
    connection
        .execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|e| e.to_string())?;
    migration
}

pub fn with_db<T>(db: &Db, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> AppResult<T> {
    let connection = db.lock().map_err(|_| "Database lock failed".to_string())?;
    f(&connection).map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "tests/connection.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/migration_compatibility.rs"]
mod migration_compatibility;

#[cfg(test)]
#[path = "tests/message_identity_migration.rs"]
mod message_identity_migration;
