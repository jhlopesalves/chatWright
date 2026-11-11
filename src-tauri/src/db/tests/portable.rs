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
    let user_id = db::new_id();
    PortableConversation {
        version: 2,
        id: db::new_id(),
        title: "Synthetic portable test".into(),
        provider_id: "openai".into(),
        model_id: "synthetic-no-inference".into(),
        created_at: "2026-11-10T10:00:00.000000000Z".into(),
        updated_at: "2026-11-10T10:00:01.000000000Z".into(),
        messages: vec![
            PortableMessage {
                id: user_id.clone(),
                position: 0,
                predecessor_id: None,
                role: "user".into(),
                content: "Synthetic question".into(),
                status: "complete".into(),
                created_at: "2026-11-10T10:00:00.000000000Z".into(),
                provider_id: None,
                model_id: None,
            },
            PortableMessage {
                id: db::new_id(),
                position: 1,
                predecessor_id: Some(user_id),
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
        13
    );
}

#[test]
fn invalid_versions_duplicates_unknown_fields_and_ordering_fail() {
    let data = fixture();
    for mutate in [
        |x: &mut PortableConversation| x.version = 1,
        |x: &mut PortableConversation| x.messages.push(x.messages[0].clone()),
        |x: &mut PortableConversation| x.messages[1].predecessor_id = None,
        |x: &mut PortableConversation| x.messages[0].status = "partial".into(),
        |x: &mut PortableConversation| x.messages[0].id = "../../secret".into(),
        |x: &mut PortableConversation| x.messages[0].created_at = "not a timestamp".into(),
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

fn append(data: &mut PortableConversation, role: &str, text: &str) {
    let predecessor_id = data.messages.last().map(|message| message.id.clone());
    data.messages.push(PortableMessage {
        id: db::new_id(),
        position: data.messages.len() as i64,
        predecessor_id,
        role: role.into(),
        content: text.into(),
        status: "complete".into(),
        // Deliberately earlier than the conversation and identical on devices.
        created_at: "2024-01-01T01:00:00-03:00".into(),
        provider_id: (role == "assistant").then(|| "openai".into()),
        model_id: (role == "assistant").then(|| "synthetic-no-inference".into()),
    });
}

#[test]
fn competing_turns_and_independent_responses_reject_without_mutation_and_allow_retry() {
    for first_role in ["user", "assistant"] {
        let a = Store::new();
        let b = Store::new();
        let base = fixture();
        apply(&a.db, &base).unwrap();
        apply(&b.db, &base).unwrap();
        let mut left = base.clone();
        let mut right = base.clone();
        append(&mut left, first_role, "Ubuntu continuation");
        append(&mut right, first_role, "Android continuation");
        if first_role == "user" {
            append(&mut left, "assistant", "Answer to Ubuntu only");
            append(&mut right, "assistant", "Answer to Android only");
        }
        apply(&a.db, &left).unwrap();
        apply(&b.db, &right).unwrap();
        for (store, incoming, unchanged) in [(&a, &right, &left), (&b, &left, &right)] {
            let changes = store.db.lock().unwrap().total_changes();
            for _ in 0..2 {
                assert!(apply(&store.db, incoming).unwrap_err().contains("Conflict"));
                assert_eq!(
                    export(&store.db, &base.id).unwrap().as_ref(),
                    Some(unchanged)
                );
            }
            assert_eq!(store.db.lock().unwrap().total_changes(), changes);
        }
        // Rejected conflicts leave a compatible retry usable, without selecting
        // either conflicting dialogue as an automatic winner.
        let mut compatible = left.clone();
        append(&mut compatible, "user", "Explicit linear follow-up");
        assert_eq!(apply(&a.db, &compatible).unwrap(), compatible);
        assert_eq!(apply(&a.db, &base).unwrap(), compatible);
        let mut divergent = compatible.clone();
        divergent.messages[0].content = "Changed same identity".into();
        assert!(apply(&a.db, &divergent).unwrap_err().contains("Conflict"));
        divergent = compatible.clone();
        divergent.title = "Changed title".into();
        assert!(apply(&a.db, &divergent).is_err());
        assert_eq!(export(&a.db, &base.id).unwrap(), Some(compatible));
    }
}

#[test]
fn equal_timestamps_clock_skew_pagination_restart_and_repeated_import_keep_order() {
    let directory = std::env::temp_dir().join(format!("chatwright-order-{}", db::new_id()));
    let path = directory.join("synthetic.sqlite3");
    let mut data = fixture();
    data.messages[0].created_at = "2026-11-10T10:00:00+00:00".into();
    data.messages[1].created_at = data.messages[0].created_at.clone();
    append(&mut data, "user", "Clock behind");
    data.messages[2].created_at = "2020-01-01T00:00:00.123-03:00".into();
    append(&mut data, "assistant", "Clock ahead");
    data.messages[3].created_at = "2030-01-01T00:00:00Z".into();
    data.validate().unwrap();
    for reopen in 0..2 {
        let database = db::open(&path).unwrap();
        apply(&database, &data).unwrap();
        let changes = database.lock().unwrap().total_changes();
        apply(&database, &data).unwrap();
        assert_eq!(database.lock().unwrap().total_changes(), changes);
        let page = db::message_page(
            &database,
            &data.id,
            db::MessagePageInput {
                limit: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(page.has_more_before);
        assert_eq!(
            page.messages.iter().map(|m| &m.id).collect::<Vec<_>>(),
            data.messages[2..].iter().map(|m| &m.id).collect::<Vec<_>>()
        );
        let earlier = db::message_page(
            &database,
            &data.id,
            db::MessagePageInput {
                before: page.before_cursor,
                limit: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!earlier.has_more_before);
        assert!(earlier.has_more_after);
        assert_eq!(earlier.messages[0].id, data.messages[0].id);
        assert_eq!(export(&database, &data.id).unwrap(), Some(data.clone()));
        if reopen == 0 {
            database.lock().unwrap().execute_batch("VACUUM").unwrap();
        }
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn unresolved_predecessors_missing_fields_and_v1_payloads_are_rejected_before_mutation() {
    let store = Store::new();
    let data = fixture();
    for mutate in [
        |x: &mut PortableConversation| x.messages[0].predecessor_id = Some(db::new_id()),
        |x: &mut PortableConversation| x.messages[1].predecessor_id = Some(db::new_id()),
        |x: &mut PortableConversation| x.messages[1].position = 0,
        |x: &mut PortableConversation| x.messages[1].position = i64::MAX,
        |x: &mut PortableConversation| x.messages.reverse(),
    ] {
        let mut invalid = data.clone();
        mutate(&mut invalid);
        assert!(apply(&store.db, &invalid).is_err());
        assert!(db::list_conversations(&store.db).unwrap().is_empty());
    }
    for field in ["predecessorId", "position", "providerId", "modelId"] {
        let mut value = serde_json::to_value(&data).unwrap();
        value["messages"][0].as_object_mut().unwrap().remove(field);
        assert!(
            PortableConversation::decode(&serde_json::to_vec(&value).unwrap()).is_err(),
            "{field}"
        );
    }
    let mut old = serde_json::to_value(&data).unwrap();
    old["version"] = serde_json::json!(1);
    for message in old["messages"].as_array_mut().unwrap() {
        message.as_object_mut().unwrap().remove("position");
        message.as_object_mut().unwrap().remove("predecessorId");
    }
    assert!(
        PortableConversation::decode(&serde_json::to_vec(&old).unwrap())
            .unwrap_err()
            .contains("v1")
    );
}

#[test]
fn imported_acquisition_and_branch_copy_are_distinct_and_nonbillable() {
    let store = Store::new();
    let data = fixture();
    apply(&store.db, &data).unwrap();
    let messages = db::list_messages(&store.db, &data.id).unwrap();
    assert!(messages
        .iter()
        .all(|m| m.provenance == "imported" && !m.history_copy && !m.usage_local));
    let branch = db::branch_conversation(&store.db, &data.id, &data.messages[1].id).unwrap();
    let copies = db::list_messages(&store.db, &branch.id).unwrap();
    assert!(copies
        .iter()
        .all(|m| m.provenance == "branch_copy" && m.history_copy && !m.usage_local));
    assert_eq!(copies[0].position, 0);
    assert_eq!(copies[1].position, 1);
    assert_eq!(
        copies[1].predecessor_id.as_deref(),
        Some(copies[0].id.as_str())
    );
    let edited = db::branch_with_edited_user_message(
        &store.db,
        &data.id,
        &data.messages[0].id,
        "Edited imported question",
    )
    .unwrap();
    let edited_messages = db::list_messages(&store.db, &edited.id).unwrap();
    assert_eq!(edited_messages[0].provenance, "local");
    assert!(!edited_messages[0].history_copy);
    for id in [&data.id, &branch.id, &edited.id] {
        let usage = db::usage(&store.db, "conversation", Some(id), None, None).unwrap();
        assert!(usage.by_model.is_empty());
        assert_eq!(usage.unknown_cost_count, 0);
    }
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

#[test]
fn genuine_local_accounting_and_acquisition_survive_an_unsupported_import() {
    let store = Store::new();
    let mut data = fixture();
    // Build an ordinary local history using the same persistence entry points.
    let chat = db::create_conversation(&store.db, None, Some(("openai", "synthetic-no-inference")))
        .unwrap();
    let accepted = db::accept_generation_turn(
        &store.db,
        &chat,
        Some(db::NewUserTurn {
            content: "Synthetic question",
            attachment_ids: &[],
            modes: &[],
            study_response: false,
        }),
        None,
        || Ok(()),
    )
    .unwrap();
    let user = accepted.user.unwrap();
    let reply = accepted.assistant;
    db::test_support::finish_web(
        &store.db,
        &reply,
        "complete",
        &crate::web::WebResult::default(),
        Some(0.125),
        None,
    )
    .unwrap();
    data.id = chat.id.clone();
    data.title = "Synthetic question".into();
    data.created_at = chat.created_at.clone();
    data.messages[0].id = user.id.clone();
    data.messages[0].created_at = user.created_at.clone();
    data.messages[1].id = reply.id.clone();
    data.messages[1].predecessor_id = Some(user.id);
    let before = serde_json::to_value(db::list_messages(&store.db, &chat.id).unwrap()).unwrap();
    let usage = db::usage(&store.db, "conversation", Some(&chat.id), None, None).unwrap();
    assert_eq!(usage.reported_cost_usd, 0.125);
    // This campaign's text-only contract cannot transfer provider state or
    // accounting. Reject the whole operation rather than drop local evidence.
    assert!(apply(&store.db, &data).is_err());
    assert_eq!(
        serde_json::to_value(db::list_messages(&store.db, &chat.id).unwrap()).unwrap(),
        before
    );
    let saved = db::list_messages(&store.db, &chat.id).unwrap();
    assert!(saved
        .iter()
        .all(|message| message.provenance == "local" && message.usage_local));
    let branch = db::branch_conversation(&store.db, &chat.id, &reply.id).unwrap();
    assert!(
        db::usage(&store.db, "conversation", Some(&branch.id), None, None)
            .unwrap()
            .by_model
            .is_empty()
    );
    assert_eq!(
        db::usage(&store.db, "conversation", Some(&chat.id), None, None)
            .unwrap()
            .reported_cost_usd,
        0.125
    );
}

#[test]
fn legacy_history_requires_an_explicit_future_baseline_policy_before_exchange() {
    let store = Store::new();
    let data = fixture();
    let connection = store.db.lock().unwrap();
    connection.execute("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6)",params![data.id,data.title,data.provider_id,data.model_id,data.created_at,data.updated_at]).unwrap();
    connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provenance,usage_local,history_copy) VALUES (?1,?2,'user','Origin unknown','complete',?3,'legacy_unknown',0,1)",params![data.messages[0].id,data.id,data.created_at]).unwrap();
    drop(connection);
    assert!(export(&store.db, &data.id).unwrap_err().contains("legacy"));
    let message = db::list_messages(&store.db, &data.id).unwrap().remove(0);
    assert_eq!(message.provenance, "legacy_unknown");
    assert!(!message.usage_local);
    assert!(message.history_copy); // Compatibility bit is not branch evidence.
}
