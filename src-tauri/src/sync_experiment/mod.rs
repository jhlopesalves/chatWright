//! Development-only synthetic lab. Feature builds never open the normal store.
mod exchange;
#[cfg(test)]
mod tests;
mod transport;

use crate::db::{
    self,
    portable::{self, PortableConversation, PortableMessage},
    AppResult, Db,
};
use rusqlite::{params, Transaction};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub(crate) const CONVERSATION: &str = "11111111-1111-4111-8111-111111111111";

/// A fixed dedicated child directory is the only application store in lab builds.
/// No path supplied through IPC or Firebase can influence this selection.
pub(crate) fn isolated_directory(base: &Path) -> AppResult<PathBuf> {
    let directory = base.join("synthetic-sync-v2");
    if directory.is_symlink() {
        return Err("Synthetic lab directory must not be a symlink".into());
    }
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let marker = directory.join("SYNTHETIC-ONLY");
    if !marker.exists() {
        if std::fs::read_dir(&directory)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
        {
            return Err("Refusing to adopt a non-empty unmarked lab directory".into());
        }
        std::fs::write(
            &marker,
            b"ChatWright synchronisation lab: synthetic data only\n",
        )
        .map_err(|e| e.to_string())?;
    }
    if marker.is_symlink()
        || std::fs::read(&marker).map_err(|e| e.to_string())?
            != b"ChatWright synchronisation lab: synthetic data only\n"
    {
        return Err("Invalid synthetic lab marker".into());
    }
    for name in [
        "personal-chat.sqlite3",
        "personal-chat.sqlite3-wal",
        "personal-chat.sqlite3-shm",
        "personal-chat.sqlite3-journal",
    ] {
        if directory.join(name).is_symlink() {
            return Err("Synthetic database files must not be symlinks".into());
        }
    }
    Ok(directory)
}

fn fixture() -> PortableConversation {
    PortableConversation {
        version: 2,
        id: CONVERSATION.into(),
        title: "Synthetic sync conversation".into(),
        provider_id: "openai".into(),
        model_id: "synthetic-no-inference".into(),
        created_at: "2026-11-10T10:00:00.000000000Z".into(),
        updated_at: "2026-11-10T10:00:01.000000000Z".into(),
        messages: vec![
            PortableMessage {
                id: "22222222-2222-4222-8222-222222222222".into(),
                position: 0,
                predecessor_id: None,
                role: "user".into(),
                content: "Synthetic Ubuntu question: does portable history survive transfer?"
                    .into(),
                status: "complete".into(),
                created_at: "2026-11-10T10:00:00.000000000Z".into(),
                provider_id: None,
                model_id: None,
            },
            PortableMessage {
                id: "33333333-3333-4333-8333-333333333333".into(),
                position: 1,
                predecessor_id: Some("22222222-2222-4222-8222-222222222222".into()),
                role: "assistant".into(),
                content: "Synthetic answer: SQLite remains the local source of application state."
                    .into(),
                status: "complete".into(),
                created_at: "2026-11-10T10:00:01.000000000Z".into(),
                provider_id: Some("openai".into()),
                model_id: Some("synthetic-no-inference".into()),
            },
        ],
    }
}

/// Insert only lab-owned synthetic text. Production defaults and ordering/FTS
/// triggers supply local acquisition, accounting eligibility and the next head.
/// No tokens, prices, provider state or provider execution are manufactured.
fn insert_local(
    tx: &Transaction<'_>,
    conversation: &str,
    message: &PortableMessage,
) -> AppResult<()> {
    tx.execute(
        "INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id)
         VALUES (?1,?2,?3,?4,'complete',?5,?6,?7)",
        params![message.id,conversation,message.role,message.content,message.created_at,message.provider_id,message.model_id],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

fn seed(db: &Db) -> AppResult<()> {
    let data = fixture();
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let existing = portable::read(&tx, CONVERSATION)?;
    if let Some(local) = &existing {
        local.merge(&data)?;
    } else {
        tx.execute(
            "INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at)
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![
                data.id,
                data.title,
                data.provider_id,
                data.model_id,
                data.created_at,
                data.updated_at
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    for message in &data.messages[existing
        .as_ref()
        .map_or(0, |local| local.messages.len())
        .min(data.messages.len())..]
    {
        insert_local(&tx, CONVERSATION, message)?;
    }
    portable::read(&tx, CONVERSATION)?;
    tx.commit().map_err(|e| e.to_string())
}

fn append(db: &Db, device: &str) -> AppResult<()> {
    let (id, time, content) = match device {
        "ubuntu" => (
            "44444444-4444-4444-8444-444444444444",
            "2026-11-10T10:00:02.000000000Z",
            "Synthetic Ubuntu continuation while disconnected.",
        ),
        "android" => (
            "55555555-5555-4555-8555-555555555555",
            "2026-11-10T10:00:03.000000000Z",
            "Synthetic Android continuation while disconnected.",
        ),
        _ => return Err("Unknown synthetic device".into()),
    };
    // Validation, repeat detection, insertion and activity update share one lock
    // and transaction. A concurrent sync cannot interpose a different head.
    let mut connection = db.lock().map_err(|_| "Database lock failed")?;
    let tx = connection.transaction().map_err(|e| e.to_string())?;
    let data = portable::read(&tx, CONVERSATION)?
        .ok_or("Seed or retrieve the synthetic conversation first")?;
    if let Some(existing) = data.messages.iter().find(|m| m.id == id) {
        if existing.role != "user"
            || existing.content != content
            || existing.created_at != time
            || existing.provider_id.is_some()
            || existing.model_id.is_some()
        {
            return Err("Conflict: synthetic identity already has different content".into());
        }
        // A remotely acquired copy keeps its imported metadata on repeat.
        return Ok(());
    }
    insert_local(
        &tx,
        CONVERSATION,
        &PortableMessage {
            id: id.into(),
            position: -1, // Not inserted: the SQLite trigger assigns the next position.
            predecessor_id: None,
            role: "user".into(),
            content: content.into(),
            status: "complete".into(),
            created_at: time.into(),
            provider_id: None,
            model_id: None,
        },
    )?;
    tx.execute(
        "UPDATE conversations SET updated_at=?2 WHERE id=?1",
        params![CONVERSATION, data.updated_at.max(time.into())],
    )
    .map_err(|e| e.to_string())?;
    // Bounds and portable eligibility must still hold; failure rolls back append.
    portable::read(&tx, CONVERSATION)?;
    tx.commit().map_err(|e| e.to_string())
}

async fn operate(db: &Db, action: &str, host: &str) -> AppResult<Value> {
    match action {
        "seed" => {
            seed(db)?;
        }
        "append-ubuntu" => append(db, "ubuntu")?,
        "append-android" => append(db, "android")?,
        "sync" | "sync-offline" => {
            let transport =
                transport::Firebase::sign_in(host, "owner", action == "sync-offline").await?;
            exchange::synchronise(db, &transport, CONVERSATION).await?;
        }
        "inspect" => {}
        _ => return Err("Unknown lab operation".into()),
    }
    // These are the same persistence interfaces used by ordinary Tauri commands.
    let conversations = db::list_conversations(db)?;
    let messages = if conversations.is_empty() {
        vec![]
    } else {
        db::list_messages(db, CONVERSATION)?
    };
    Ok(
        json!({"conversationCount":conversations.len(),"messageCount":messages.len(),
        "conversationIds":conversations.iter().map(|c|&c.id).collect::<Vec<_>>(),
        "messageIds":messages.iter().map(|m|&m.id).collect::<Vec<_>>(),
        "portable":portable::export(db,CONVERSATION)?}),
    )
}

#[tauri::command]
pub(crate) async fn sync_experiment(
    state: tauri::State<'_, crate::state::AppState>,
    action: String,
) -> AppResult<Value> {
    let host = if cfg!(target_os = "android") {
        "10.0.2.2"
    } else {
        "127.0.0.1"
    };
    operate(&state.db, &action, host).await
}

/// Explicit CLI entry point for the same operations used by the Tauri lab.
/// The supplied root is narrowed to a marked synthetic-only child directory.
pub fn cli(root: &Path, action: &str) -> Result<Value, String> {
    let directory = isolated_directory(root)?;
    let db = db::open(&directory.join("personal-chat.sqlite3"))?;
    tauri::async_runtime::block_on(operate(&db, action, "127.0.0.1"))
}
