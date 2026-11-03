use crate::db::{
    get_conversation, list_conversations, new_id, open, set_setting, setting, start_chat,
    update_conversation, web_settings, ConversationPatch, StartChatInput,
};
use serde_json::json;

#[test]
fn web_preferences_validate_without_changing_other_settings_or_creating_chats() {
    let path =
        std::env::temp_dir().join(format!("personal-chat-web-settings-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    set_setting(&database, "personal_instructions", "Keep this").unwrap();
    let valid = crate::web::WebSettings {
        openrouter_search_engine: "parallel".into(),
        max_tool_calls: 5,
    };
    crate::db::save_settings(&database, "Keep this", None, None, None, &valid).unwrap();
    assert_eq!(web_settings(&database).unwrap(), valid);
    assert!(list_conversations(&database).unwrap().is_empty());
    for invalid in [
        crate::web::WebSettings {
            max_tool_calls: 100,
            ..valid.clone()
        },
        crate::web::WebSettings {
            openrouter_search_engine: "unsupported".into(),
            ..valid.clone()
        },
    ] {
        assert!(
            crate::db::save_settings(&database, "Rejected", None, None, None, &invalid).is_err()
        );
        assert_eq!(web_settings(&database).unwrap(), valid);
    }
    set_setting(&database, "max_web_tool_calls", "100").unwrap();
    assert_eq!(web_settings(&database).unwrap().max_tool_calls, 3);
    assert_eq!(
        web_settings(&database).unwrap().openrouter_search_engine,
        "parallel"
    );
    let input: StartChatInput = serde_json::from_value(
        json!({"providerId":"openai","modelId":"model","generationSettings":{}}),
    )
    .unwrap();
    assert_eq!(input.web_mode, "off");
    let chat = start_chat(&database, input, "First turn").unwrap();
    assert_eq!(chat.conversation.web_mode, "off");
    let bad_patch: ConversationPatch = serde_json::from_value(json!({"webMode":"on"})).unwrap();
    assert!(update_conversation(&database, &chat.conversation.id, bad_patch).is_err());
    assert_eq!(
        get_conversation(&database, &chat.conversation.id)
            .unwrap()
            .web_mode,
        "off"
    );
    assert_eq!(
        setting(&database, "personal_instructions")
            .unwrap()
            .as_deref(),
        Some("Keep this")
    );
    drop(database);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn settings_save_rolls_back_all_preferences_and_keys_on_last_write_failure() {
    let database = crate::db::test_support::memory_database();
    let web = crate::web::WebSettings::default();
    crate::db::save_settings(
        &database,
        "Original",
        Some(12.0),
        Some("old-router"),
        Some("old-direct"),
        &web,
    )
    .unwrap();
    let snapshot = || {
        crate::db::with_db(&database, |c| {
            c.prepare("SELECT key,value FROM settings ORDER BY key")?
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap()
    };
    let original = snapshot();
    database.lock().unwrap().execute_batch("CREATE TRIGGER fail_last_setting BEFORE INSERT ON settings WHEN NEW.key='max_web_tool_calls' BEGIN SELECT RAISE(ABORT,'deliberate final setting failure'); END;").unwrap();
    let changed = crate::web::WebSettings {
        openrouter_search_engine: "parallel".into(),
        max_tool_calls: 5,
    };
    let error = crate::db::save_settings(
        &database,
        "Changed",
        Some(99.0),
        Some("new-router"),
        Some("new-direct"),
        &changed,
    )
    .unwrap_err();
    assert!(error.contains("deliberate final setting failure"));
    assert_eq!(snapshot(), original);
    database
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_last_setting;")
        .unwrap();
    crate::db::save_settings(&database, "Changed", None, None, Some("  "), &changed).unwrap();
    assert_eq!(
        setting(&database, "openrouter_api_key").unwrap().as_deref(),
        Some("old-router")
    );
    assert_eq!(
        setting(&database, "openai_api_key").unwrap().as_deref(),
        Some("")
    );
    assert_eq!(
        setting(&database, "monthly_budget").unwrap().as_deref(),
        Some("")
    );
    assert_eq!(web_settings(&database).unwrap(), changed);
}

#[test]
fn settings_validation_precedes_any_write() {
    let database = crate::db::test_support::memory_database();
    for (budget, web) in [
        (Some(f64::NAN), crate::web::WebSettings::default()),
        (Some(-1.0), crate::web::WebSettings::default()),
        (
            None,
            crate::web::WebSettings {
                max_tool_calls: 100,
                ..Default::default()
            },
        ),
    ] {
        assert!(
            crate::db::save_settings(&database, "Rejected", budget, Some("key"), None, &web)
                .is_err()
        );
        assert!(setting(&database, "personal_instructions")
            .unwrap()
            .is_none());
        assert!(setting(&database, "openrouter_api_key").unwrap().is_none());
    }
}
