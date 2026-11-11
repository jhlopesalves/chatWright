use super::*;
use crate::db;
use std::path::PathBuf;

struct Store {
    db: Db,
    directory: PathBuf,
}
impl Store {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("chatwright-portable-{}", db::new_id()));
        Self {
            db: db::open(&directory.join("synthetic.sqlite3")).unwrap(),
            directory,
        }
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        // Only the random temporary directory created by this test is removed.
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn fixture() -> PortableConversation {
    PortableConversation {
        version: 1,
        id: db::new_id(),
        title: "Synthetic portable test".into(),
        provider_id: "openai".into(),
        model_id: "synthetic-no-inference".into(),
        created_at: "2026-11-10T10:00:00.000000000Z".into(),
        updated_at: "2026-11-10T10:00:01.000000000Z".into(),
        messages: vec![
            PortableMessage {
                id: db::new_id(),
                role: "user".into(),
                content: "Synthetic question".into(),
                status: "complete".into(),
                created_at: "2026-11-10T10:00:00.000000000Z".into(),
                provider_id: None,
                model_id: None,
            },
            PortableMessage {
                id: db::new_id(),
                role: "assistant".into(),
                content: "Synthetic answer".into(),
                status: "complete".into(),
                created_at: "2026-11-10T10:00:01.000000000Z".into(),
                provider_id: Some("openai".into()),
                model_id: Some("synthetic-no-inference".into()),
            },
        ],
    }
}

#[test]
fn independent_files_preserve_identity_interfaces_triggers_and_idempotency() {
    let a = Store::new();
    let b = Store::new();
    let data = fixture();
    apply(&a.db, &data).unwrap();
    let payload = export(&a.db, &data.id).unwrap().unwrap();
    apply(&b.db, &payload).unwrap();
    let changes = b.db.lock().unwrap().total_changes();
    apply(&b.db, &payload).unwrap();
    assert_eq!(b.db.lock().unwrap().total_changes(), changes);
    assert_eq!(export(&b.db, &data.id).unwrap(), Some(data.clone()));
    assert_eq!(db::list_conversations(&b.db).unwrap()[0].id, data.id);
    let messages = db::list_messages(&b.db, &data.id).unwrap();
    assert_eq!(
        messages.iter().map(|m| &m.id).collect::<Vec<_>>(),
        data.messages.iter().map(|m| &m.id).collect::<Vec<_>>()
    );
    assert_eq!(
        db::search_conversations(&b.db, "Synthetic", false, 20, 0)
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        b.db.lock()
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        12
    );
}

#[test]
fn invalid_versions_duplicates_unknown_fields_and_ordering_fail() {
    let data = fixture();
    for mutate in [
        |x: &mut PortableConversation| x.version = 2,
        |x: &mut PortableConversation| x.messages.push(x.messages[0].clone()),
        |x: &mut PortableConversation| x.messages[1].created_at = x.messages[0].created_at.clone(),
        |x: &mut PortableConversation| x.messages[0].status = "partial".into(),
        |x: &mut PortableConversation| x.messages[0].id = "../../secret".into(),
        |x: &mut PortableConversation| {
            x.messages[0].created_at = "2026-11-10T10:00:00+01:00".into()
        },
        |x: &mut PortableConversation| x.messages[0].content = "x".repeat(65537),
    ] {
        let mut invalid = data.clone();
        mutate(&mut invalid);
        assert!(invalid.validate().is_err());
    }
    let mut json = serde_json::to_value(&data).unwrap();
    json["apiKey"] = serde_json::json!("secret");
    assert!(PortableConversation::decode(&serde_json::to_vec(&json).unwrap()).is_err());
    assert!(PortableConversation::decode(&vec![b' '; MAX_BYTES + 1]).is_err());
}

#[test]
fn offline_union_converges_without_overwriting_divergent_records() {
    let a = Store::new();
    let b = Store::new();
    let base = fixture();
    apply(&a.db, &base).unwrap();
    apply(&b.db, &base).unwrap();
    let mut left = base.clone();
    let mut right = base.clone();
    for (data, time, content) in [
        (
            &mut left,
            "2026-11-10T10:00:02.000000000Z",
            "Ubuntu offline",
        ),
        (
            &mut right,
            "2026-11-10T10:00:03.000000000Z",
            "Android offline",
        ),
    ] {
        let mut message = base.messages[0].clone();
        message.id = db::new_id();
        message.created_at = time.into();
        message.content = content.into();
        data.messages.push(message);
        data.updated_at = time.into();
    }
    apply(&a.db, &left).unwrap();
    apply(&b.db, &right).unwrap();
    apply(&a.db, &right).unwrap();
    apply(&b.db, &left).unwrap();
    assert_eq!(
        export(&a.db, &base.id).unwrap(),
        export(&b.db, &base.id).unwrap()
    );
    assert_eq!(db::list_messages(&a.db, &base.id).unwrap().len(), 4);
    let before = export(&a.db, &base.id).unwrap();
    right.messages[0].content = "Divergence".into();
    assert!(apply(&a.db, &right).unwrap_err().contains("Conflict"));
    assert_eq!(export(&a.db, &base.id).unwrap(), before);
    right = base.clone();
    right.title = "Changed title".into();
    assert!(apply(&a.db, &right).is_err());
}

#[test]
fn failed_second_insert_rolls_back_conversation_messages_and_search() {
    let store = Store::new();
    let existing = fixture();
    apply(&store.db, &existing).unwrap();
    let mut incoming = fixture();
    incoming.messages[1].id = existing.messages[1].id.clone();
    assert!(apply(&store.db, &incoming).is_err());
    let connection = store.db.lock().unwrap();
    for (table, count) in [
        ("conversations", 1),
        ("messages", 2),
        ("search_documents", 3),
    ] {
        assert_eq!(
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            count
        );
    }
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))
            .unwrap(),
        0
    );
}

#[test]
fn excluded_dependencies_and_secrets_never_enter_payloads() {
    let store = Store::new();
    let data = fixture();
    apply(&store.db, &data).unwrap();
    db::set_setting(&store.db, "openai_api_key", "SECRET-SENTINEL").unwrap();
    let bytes = serde_json::to_vec(&export(&store.db, &data.id).unwrap()).unwrap();
    assert!(!String::from_utf8(bytes)
        .unwrap()
        .contains("SECRET-SENTINEL"));
    for column in ["provider_state", "request_id", "error", "pricing_snapshot"] {
        store
            .db
            .lock()
            .unwrap()
            .execute(
                &format!("UPDATE messages SET {column}='SECRET-SENTINEL' WHERE id=?1"),
                [&data.messages[1].id],
            )
            .unwrap();
        assert!(export(&store.db, &data.id).is_err());
        store
            .db
            .lock()
            .unwrap()
            .execute(
                &format!("UPDATE messages SET {column}=NULL WHERE id=?1"),
                [&data.messages[1].id],
            )
            .unwrap();
    }
    store
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO message_request_modes(message_id,mode) VALUES (?1,'study')",
            [&data.messages[0].id],
        )
        .unwrap();
    assert!(export(&store.db, &data.id).is_err());
    assert!(apply(&store.db, &data).is_err());
}

#[test]
fn every_dependent_history_kind_is_rejected_without_truncation() {
    for dependency in [
        "attachment",
        "web",
        "tool",
        "surface",
        "folder",
        "assistant",
        "branch",
    ] {
        let store = Store::new();
        let data = fixture();
        apply(&store.db, &data).unwrap();
        let connection = store.db.lock().unwrap();
        match dependency {
            "attachment" => {
                connection.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES ('attachment','private.txt','text/plain','text','SECRET-LOCAL-PATH',1,'synthetic',?1)",[&data.created_at]).unwrap();
                connection.execute("INSERT INTO message_attachments(message_id,attachment_id,position) VALUES (?1,'attachment',0)",[&data.messages[0].id]).unwrap();
            }
            "web" => {
                connection.execute("INSERT INTO message_web(message_id,enabled,used,included_in_reported_total,unknown_cost) VALUES (?1,0,0,0,0)",[&data.messages[0].id]).unwrap();
            }
            "tool" => {
                connection.execute("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,status,sequence,started_at) VALUES ('tool',?1,'call','never-execute','{}','complete',0,?2)",params![data.messages[0].id,data.created_at]).unwrap();
            }
            "surface" => {
                connection.execute("INSERT INTO message_surfaces(id,message_id,kind,payload_json,sequence,created_at) VALUES ('surface',?1,'chart','{}',0,?2)",params![data.messages[0].id,data.created_at]).unwrap();
            }
            "folder" => {
                connection
                    .execute(
                        "INSERT INTO folders(id,name,created_at) VALUES ('folder','synthetic',?1)",
                        [&data.created_at],
                    )
                    .unwrap();
                connection
                    .execute(
                        "UPDATE conversations SET folder_id='folder' WHERE id=?1",
                        [&data.id],
                    )
                    .unwrap();
            }
            "assistant" => {
                connection.execute("INSERT INTO assistants(id,name,created_at,updated_at) VALUES ('assistant','synthetic',?1,?1)",[&data.created_at]).unwrap();
                connection
                    .execute(
                        "UPDATE conversations SET assistant_id='assistant' WHERE id=?1",
                        [&data.id],
                    )
                    .unwrap();
            }
            "branch" => {
                connection
                    .execute(
                        "UPDATE conversations SET branched_from_message_id=?2 WHERE id=?1",
                        params![data.id, data.messages[0].id],
                    )
                    .unwrap();
            }
            _ => unreachable!(),
        }
        drop(connection);
        assert!(export(&store.db, &data.id).is_err(), "{dependency}");
        assert!(apply(&store.db, &data).is_err(), "{dependency}");
        assert_eq!(db::list_messages(&store.db, &data.id).unwrap().len(), 2);
    }
}

#[test]
fn imported_history_does_not_fabricate_usage_or_unknown_cost() {
    let store = Store::new();
    let data = fixture();
    apply(&store.db, &data).unwrap();
    let usage = db::usage(&store.db, "conversation", Some(&data.id), None, None).unwrap();
    assert_eq!(usage.unknown_cost_count, 0);
    assert!(usage.by_model.is_empty());
}
