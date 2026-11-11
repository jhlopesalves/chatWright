use crate::db::{self, test_support::memory_database, NewUserTurn};
use crate::generation::RequestMode;
use serde_json::json;

#[test]
fn turn_acceptance_returns_authoritative_rows_and_retry_never_duplicates_the_user() {
    let db = memory_database();
    let chat = db::create_conversation(&db, None, Some(("openai", "fixture"))).unwrap();
    let accepted = db::accept_generation_turn(
        &db,
        &chat,
        Some(NewUserTurn {
            content: " First\nquestion ",
            attachment_ids: &[],
            modes: &[RequestMode::Study],
            study_response: true,
        }),
        None,
        || Ok(()),
    )
    .unwrap();
    let user = accepted.user.unwrap();
    assert_eq!(user.content, "First\nquestion");
    assert_eq!(user.request_modes, [RequestMode::Study]);
    assert!(user.study_response);
    assert_eq!(accepted.assistant.status, "partial");
    assert_eq!(accepted.assistant.provider_id.as_deref(), Some("openai"));
    assert_eq!(user.provenance, "local");
    assert_eq!(accepted.assistant.provenance, "local");
    assert!(user.usage_local && accepted.assistant.usage_local);
    assert_eq!((user.position, accepted.assistant.position), (0, 1));
    assert_eq!(
        accepted.assistant.predecessor_id.as_deref(),
        Some(user.id.as_str())
    );
    assert_eq!(
        db::get_conversation(&db, &chat.id).unwrap().title,
        "First question"
    );
    let retry =
        db::accept_generation_turn(&db, &chat, None, Some(&accepted.assistant.id), || Ok(()))
            .unwrap();
    assert!(retry.user.is_none());
    assert_ne!(retry.assistant.id, accepted.assistant.id);
    let messages = db::list_messages(&db, &chat.id).unwrap();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages.iter().filter(|m| m.role == "user").count(), 1);
    assert_eq!(messages[0].id, user.id);
    assert!(messages[0].study_response);
}

#[test]
fn stale_preparation_cannot_attach_a_response_to_unseen_history() {
    let database = memory_database();
    let chat = db::test_support::fixture_chat(&database);
    let prepared = db::generation_history(&database, &chat.id).unwrap();
    let unseen = db::insert_user_message(&database, &chat.id, "Unseen continuation", &[]).unwrap();
    let changes = database.lock().unwrap().total_changes();
    for retry in [true, false] {
        let result = db::accept_generation_turn(
            &database,
            &chat,
            (!retry).then_some(NewUserTurn {
                content: "Prepared question",
                attachment_ids: &[],
                modes: &[],
                study_response: false,
            }),
            prepared.last().map(|m| m.id.as_str()),
            || Ok(()),
        );
        assert!(result.err().unwrap().contains("history changed"));
        assert_eq!(database.lock().unwrap().total_changes(), changes);
    }
    let accepted =
        db::accept_generation_turn(&database, &chat, None, Some(&unseen.id), || Ok(())).unwrap();
    assert_eq!(
        accepted.assistant.predecessor_id.as_deref(),
        Some(unseen.id.as_str())
    );
}

#[test]
fn turn_acceptance_cancellation_at_commit_rolls_back_all_new_rows() {
    let db = memory_database();
    let chat = db::create_conversation(&db, None, Some(("openai", "fixture"))).unwrap();
    let checks = std::cell::Cell::new(0);
    let cancelled = || {
        checks.set(checks.get() + 1);
        if checks.get() == 2 {
            Err("Cancelled".into())
        } else {
            Ok(())
        }
    };
    assert!(db::accept_generation_turn(
        &db,
        &chat,
        Some(NewUserTurn {
            content: "question",
            attachment_ids: &[],
            modes: &[RequestMode::Study],
            study_response: true,
        }),
        None,
        cancelled
    )
    .is_err());
    assert!(db::list_messages(&db, &chat.id).unwrap().is_empty());
    assert_eq!(
        db::get_conversation(&db, &chat.id).unwrap().title,
        chat.title
    );
    assert_eq!(
        db::get_conversation(&db, &chat.id).unwrap().updated_at,
        chat.updated_at
    );
    db::with_db(&db, |c| {
        assert_eq!(
            c.query_row("SELECT count(*) FROM message_request_modes", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn pending_preparation_cancellation_at_commit_rolls_back_the_conversation() {
    let db = memory_database();
    let checks = std::cell::Cell::new(0);
    let result = db::start_chat_with_request(
        &db,
        db::StartChatInput {
            assistant_id: None,
            folder_id: None,
            provider_id: "openai".into(),
            model_id: "fixture".into(),
            generation_settings: json!({}),
            web_mode: "off".into(),
        },
        "question",
        &[],
        &[RequestMode::Study],
        || {
            checks.set(checks.get() + 1);
            if checks.get() == 2 {
                Err("Cancelled".into())
            } else {
                Ok(())
            }
        },
    );
    assert!(result.is_err());
    assert!(db::list_conversations(&db).unwrap().is_empty());
    db::with_db(&db, |c| {
        for table in ["messages", "message_request_modes"] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
        }
        Ok(())
    })
    .unwrap();
}
