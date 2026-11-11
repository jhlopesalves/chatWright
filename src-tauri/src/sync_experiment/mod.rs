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
        std::fs::write(&marker, b"ChatWright Campaign 03A synthetic data only\n")
            .map_err(|e| e.to_string())?;
    }
    if marker.is_symlink()
        || std::fs::read(&marker).map_err(|e| e.to_string())?
            != b"ChatWright Campaign 03A synthetic data only\n"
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
        title: "Campaign 02B synthetic conversation".into(),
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

fn append(db: &Db, device: &str) -> AppResult<()> {
    let mut data = portable::export(db, CONVERSATION)?
        .ok_or("Seed or retrieve the synthetic conversation first")?;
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
    if data.messages.iter().any(|m| m.id == id) {
        return Ok(());
    }
    data.messages.push(PortableMessage {
        id: id.into(),
        position: data.messages.len() as i64,
        predecessor_id: data.messages.last().map(|message| message.id.clone()),
        role: "user".into(),
        content: content.into(),
        status: "complete".into(),
        created_at: time.into(),
        provider_id: None,
        model_id: None,
    });
    data.updated_at = data.updated_at.max(time.into());
    portable::apply(db, &data)?;
    Ok(())
}

async fn operate(db: &Db, action: &str, host: &str) -> AppResult<Value> {
    match action {
        "seed" => {
            portable::apply(db, &fixture())?;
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
