use crate::db::{
    create_conversation, delete_assistant, finish_message, get_assistant, get_conversation,
    insert_message, list_messages, list_models, new_id, open, replace_models, search_conversations,
    setting, usage, web_settings, with_db, MessageOutcome, Model,
};
use rusqlite::Connection;
use serde_json::json;

#[test]
fn v07_migration_populates_search_without_rewriting_history() {
    let path = std::env::temp_dir().join(format!("personal-chat-v07-search-{}.sqlite3", new_id()));
    {
        let c = Connection::open(&path).unwrap();
        for migration in [
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/001_initial.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/002_model_reasoning.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/003_providers.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/004_preserve_assistant_chats.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/005_model_intelligence.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/006_attachments_and_branches.sql"
            )),
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/migrations/007_web_access.sql"
            )),
        ] {
            c.execute_batch(migration).unwrap();
        }
        c.execute_batch("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Archived research','openrouter','m','2026-10-07','2026-10-07');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES ('m','c','user','Immutable pre-migration text','complete','2026-10-07');
                INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES ('f','prior-notes.md','text/markdown','text','f',0,'hash','2026-10-07');
                INSERT INTO message_attachments VALUES ('m','f',0);").unwrap();
    }
    {
        let database = open(&path).unwrap();
        assert_eq!(
            list_messages(&database, "c").unwrap()[0].content,
            "Immutable pre-migration text"
        );
        assert_eq!(
            search_conversations(&database, "immutable", false, 50, 0).unwrap()[0]
                .message_id
                .as_deref(),
            Some("m")
        );
        assert_eq!(
            search_conversations(&database, "prior notes", false, 50, 0).unwrap()[0].category,
            "attachment"
        );
        assert_eq!(
            search_conversations(&database, "research", false, 50, 0).unwrap()[0].category,
            "metadata"
        );
        with_db(&database, |c| {
            c.execute("UPDATE conversations SET archived=1 WHERE id='c'", [])?;
            Ok(())
        })
        .unwrap();
        assert!(search_conversations(&database, "immutable", false, 50, 0)
            .unwrap()
            .is_empty());
        assert_eq!(
            search_conversations(&database, "immutable", true, 50, 0)
                .unwrap()
                .len(),
            1
        );
        with_db(&database, |c| {
            c.execute("DELETE FROM messages WHERE id='m'", [])?;
            Ok(())
        })
        .unwrap();
        assert!(search_conversations(&database, "immutable", true, 50, 0)
            .unwrap()
            .is_empty());
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn representative_v060_migration_preserves_text_attachments_and_off_defaults() {
    let directory = std::env::temp_dir().join(format!("personal-chat-v060-{}", new_id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("personal-chat.sqlite3");
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/002_model_reasoning.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/003_providers.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/004_preserve_assistant_chats.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/005_model_intelligence.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/006_attachments_and_branches.sql"
        )))
        .unwrap();
        old.execute_batch(r#"PRAGMA foreign_keys=ON;
                INSERT INTO conversations(id,title,provider_id,model_id,generation_settings,created_at,updated_at)
                VALUES ('c','Existing','openrouter','model','{"temperature":0.4}','2026-10-01','2026-10-01');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reported_cost_usd,cost_source)
                VALUES ('u','c','user','Exact original text','complete','2026-10-01',NULL,NULL,NULL,NULL,NULL,NULL),
                    ('a','c','assistant','Original reply','complete','2026-10-01','openrouter','model',12,8,0.02,'provider-reported');
                INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at,staged)
                VALUES ('file','Original.txt','text/plain','text','owned-file',4,'unchanged-sha256','2026-10-01',0);
                INSERT INTO message_attachments(message_id,attachment_id,position) VALUES ('u','file',0);
                INSERT INTO settings(key,value) VALUES ('personal_instructions','Unchanged instructions');"#).unwrap();
    }
    let database = open(&path).unwrap();
    let chat = get_conversation(&database, "c").unwrap();
    assert_eq!(chat.web_mode, "off");
    assert_eq!(chat.generation_settings, json!({"temperature":0.4}));
    let messages = list_messages(&database, "c").unwrap();
    assert_eq!(messages[0].content, "Exact original text");
    assert_eq!(messages[0].attachments.len(), 1);
    assert_eq!(messages[0].attachments[0].original_name, "Original.txt");
    assert_eq!(messages[1].content, "Original reply");
    assert_eq!(messages[1].reported_cost_usd, Some(0.02));
    assert!(messages.iter().all(|message| message.web.is_none()));
    assert_eq!(
        setting(&database, "personal_instructions")
            .unwrap()
            .as_deref(),
        Some("Unchanged instructions")
    );
    assert_eq!(
        web_settings(&database).unwrap(),
        crate::web::WebSettings::default()
    );
    assert_eq!(
        with_db(&database, |c| c
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
        .unwrap(),
        10
    );
    assert_eq!(
        with_db(&database, |c| c.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get::<_, i64>(0)
        ))
        .unwrap(),
        0
    );
    drop(database);
    // Reopening is idempotent and never enables old conversation web access.
    let database = open(&path).unwrap();
    assert_eq!(get_conversation(&database, "c").unwrap().web_mode, "off");
    drop(database);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn representative_v052_migration_preserves_text_history_and_accounting() {
    let directory = std::env::temp_dir().join(format!("personal-chat-v052-{}", new_id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("personal-chat.sqlite3");
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/002_model_reasoning.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/003_providers.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/004_preserve_assistant_chats.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/005_model_intelligence.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys=ON; INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Existing','openrouter','model','2026-10-01','2026-10-01'); INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reported_cost_usd,cost_source) VALUES ('u','c','user','Original text','complete','2026-10-01',NULL,NULL,NULL,NULL,NULL,NULL),('a','c','assistant','Original reply','complete','2026-10-01','openrouter','model',12,8,0.02,'provider-reported');").unwrap();
    }
    let database = open(&path).unwrap();
    let messages = list_messages(&database, "c").unwrap();
    assert_eq!(messages[0].content, "Original text");
    assert_eq!(messages[1].content, "Original reply");
    assert!(messages
        .iter()
        .all(|m| m.attachments.is_empty() && !m.history_copy));
    let chat = get_conversation(&database, "c").unwrap();
    assert!(chat.branched_from_conversation_id.is_none());
    assert!(chat.branched_from_message_id.is_none());
    let summary = usage(&database, "conversation", Some("c"), None, None).unwrap();
    assert_eq!(summary.prompt_tokens, 12);
    assert_eq!(summary.completion_tokens, 8);
    assert_eq!(summary.reported_cost_usd, 0.02);
    assert_eq!(
        with_db(&database, |c| c
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
        .unwrap(),
        10
    );
    assert_eq!(
        with_db(&database, |c| c.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get::<_, i64>(0)
        ))
        .unwrap(),
        0
    );
    drop(database);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn upgrades_existing_model_cache() {
    let path = std::env::temp_dir().join(format!("personal-chat-upgrade-{}.sqlite3", new_id()));
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        old.execute("INSERT INTO model_cache(id,name,fetched_at) VALUES ('old/model','Old model','2026-01-01')", []).unwrap();
    }
    {
        let database = open(&path).unwrap();
        let models = list_models(&database).unwrap();
        assert_eq!(models[0].id, "old/model");
        assert!(models[0].reasoning.is_none());
        assert_eq!(
            with_db(&database, |c| c.query_row(
                "PRAGMA user_version",
                [],
                |row| row.get::<_, i64>(0)
            ))
            .unwrap(),
            10
        );
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn migrates_v2_data_and_keeps_provider_routes_distinct() {
    let path = std::env::temp_dir().join(format!("personal-chat-v2-{}.sqlite3", new_id()));
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/002_model_reasoning.sql"
        )))
        .unwrap();
        old.pragma_update(None, "user_version", 2).unwrap();
        old.execute_batch("INSERT INTO settings VALUES ('api_key','legacy-key');
              INSERT INTO assistants(id,name,model_id,created_at,updated_at) VALUES ('a','Tutor','same','t','t');
              INSERT INTO conversations(id,assistant_id,model_id,created_at,updated_at) VALUES ('c','a','same','t','t');
              INSERT INTO messages(id,conversation_id,role,content,created_at,model_id) VALUES ('m','c','assistant','answer','t','same');
              INSERT INTO model_cache(id,name,fetched_at) VALUES ('same','Old model','t');").unwrap();
    }
    {
        let database = open(&path).unwrap();
        assert_eq!(
            setting(&database, "openrouter_api_key").unwrap().as_deref(),
            Some("legacy-key")
        );
        assert!(setting(&database, "api_key").unwrap().is_none());
        assert_eq!(
            get_assistant(&database, "a").unwrap().provider_id,
            "openrouter"
        );
        assert_eq!(
            get_conversation(&database, "c").unwrap().provider_id,
            "openrouter"
        );
        assert_eq!(
            list_messages(&database, "c").unwrap()[0]
                .provider_id
                .as_deref(),
            Some("openrouter")
        );
        let quick = create_conversation(&database, None, Some(("openai", "same"))).unwrap();
        assert!(quick.assistant_id.is_none());
        let direct = Model {
            provider_id: "openai".into(),
            id: "same".into(),
            name: "Direct".into(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec![],
            reasoning: None,
            responses_compatible: None,
            fetched_at: "t".into(),
            metadata: json!({}),
        };
        replace_models(&database, "openai", &[direct]).unwrap();
        let models = list_models(&database).unwrap();
        assert_eq!(models.len(), 2);
        assert!(models
            .iter()
            .any(|model| model.provider_id == "openrouter" && model.id == "same"));
        assert!(models
            .iter()
            .any(|model| model.provider_id == "openai" && model.id == "same"));
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn v3_database_upgrades_and_assistant_deletion_preserves_every_chat_field() {
    let path = std::env::temp_dir().join(format!("personal-chat-v3-{}.sqlite3", new_id()));
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/002_model_reasoning.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/003_providers.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        old.pragma_update(None, "user_version", 3).unwrap();
        old.execute_batch(r#"INSERT INTO assistants(id,name,provider_id,model_id,created_at,updated_at) VALUES ('a','Tutor','openai','gpt-5.1','t','t');
                INSERT INTO folders(id,name,created_at) VALUES ('f','Study','t');
                INSERT INTO conversations(id,assistant_id,title,folder_id,pinned,archived,provider_id,model_id,generation_settings,created_at,updated_at)
                VALUES ('c','a','Important','f',1,1,'openai','gpt-5.1','{"reasoning":{"effort":"high"}}','t','t');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cost_usd,request_id,provider_state)
                VALUES ('m','c','assistant','Answer','complete','t','openai','gpt-5.1',12,8,3,0.02,'resp_1','[]');"#).unwrap();
    }
    let database = open(&path).unwrap();
    assert_eq!(
        with_db(&database, |c| c
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)))
        .unwrap(),
        10
    );
    delete_assistant(&database, "a").unwrap();
    let chat = get_conversation(&database, "c").unwrap();
    assert!(chat.assistant_id.is_none());
    assert_eq!(chat.title, "Important");
    assert_eq!(chat.folder_id.as_deref(), Some("f"));
    assert!(chat.pinned && chat.archived);
    assert_eq!(
        (chat.provider_id.as_str(), chat.model_id.as_str()),
        ("openai", "gpt-5.1")
    );
    assert_eq!(chat.generation_settings["reasoning"]["effort"], "high");
    let message = &list_messages(&database, "c").unwrap()[0];
    assert_eq!(message.content, "Answer");
    assert_eq!(message.prompt_tokens, Some(12));
    assert_eq!(message.completion_tokens, Some(8));
    assert_eq!(message.reasoning_tokens, Some(3));
    assert_eq!(message.cost_usd, Some(0.02));
    assert_eq!(message.cost_source, None);
    assert_eq!(message.request_id.as_deref(), Some("resp_1"));
    assert_eq!(message.provider_state.as_deref(), Some("[]"));
    assert_eq!(
        with_db(&database, |c| c.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get::<_, i64>(0)
        ))
        .unwrap(),
        0
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn v4_cost_migration_reports_old_router_cost_and_keeps_direct_unknown() {
    let path = std::env::temp_dir().join(format!("personal-chat-v4-cost-{}.sqlite3", new_id()));
    {
        let old = Connection::open(&path).unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/001_initial.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/002_model_reasoning.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/003_providers.sql"
        )))
        .unwrap();
        old.execute_batch(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/004_preserve_assistant_chats.sql"
        )))
        .unwrap();
        old.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        old.execute_batch(r#"INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at)
                VALUES ('c','Old chat','openrouter','example/model','2026-09-30','2026-09-30');
                INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,cost_usd)
                VALUES ('r','c','assistant','Router','complete','2026-09-30','openrouter','example/model',10,2,0.03),
                       ('o','c','assistant','Direct','complete','2026-09-30','openai','gpt-5.1',10,2,NULL);"#).unwrap();
    }
    let database = open(&path).unwrap();
    let messages = list_messages(&database, "c").unwrap();
    assert_eq!(messages[0].reported_cost_usd, Some(0.03));
    assert_eq!(
        messages[0].cost_source.as_deref(),
        Some("provider-reported")
    );
    assert_eq!(messages[1].cost_source, None);
    let fresh = insert_message(
        &database,
        "c",
        "assistant",
        "Estimated",
        "partial",
        Some("openai"),
        Some("gpt-6.1-sol"),
    )
    .unwrap();
    let accounting = crate::cost::Accounting {
        cached_input_tokens: Some(7),
        cache_write_input_tokens: Some(3),
        total_tokens: Some(22),
        service_tier: Some("default".into()),
        reported_cost_usd: None,
        estimated_cost_usd: Some(0.004),
        cost_source: Some("local-estimate".into()),
        pricing_snapshot: Some(
            json!({"providerId":"openai","modelId":"gpt-6.1-sol","rates":{"input":2.0}}),
        ),
    };
    finish_message(
        &database,
        &fresh.id,
        MessageOutcome {
            content: "Estimated",
            status: "complete",
            model: None,
            prompt_tokens: Some(20),
            completion_tokens: Some(2),
            reasoning_tokens: Some(1),
            cost_usd: Some(0.004),
            request_id: Some("resp_new"),
            error: None,
            provider_state: None,
            accounting: Some(&accounting),
            web: None,
        },
    )
    .unwrap();
    let saved = list_messages(&database, "c").unwrap();
    assert_eq!(saved[2].cache_write_input_tokens, Some(3));
    assert_eq!(saved[2].service_tier.as_deref(), Some("default"));
    assert_eq!(saved[2].estimated_cost_usd, Some(0.004));
    assert_eq!(
        saved[2].pricing_snapshot.as_ref().unwrap()["rates"]["input"],
        2.0
    );
    let summary = usage(&database, "conversation", Some("c"), None, None).unwrap();
    assert_eq!(summary.reported_cost_usd, 0.03);
    assert_eq!(summary.estimated_cost_usd, 0.004);
    assert_eq!(summary.unknown_cost_count, 1);
    assert_eq!(summary.prompt_tokens, 40);
    assert_eq!(summary.completion_tokens, 6);
    assert_eq!(summary.reasoning_tokens, 1);
    assert_eq!(summary.cached_input_tokens, 7);
    assert_eq!(summary.cache_write_input_tokens, 3);
    assert!((summary.cost_usd - 0.034).abs() < 1e-10);
    assert_eq!(
        summary.cost_usd,
        summary.reported_cost_usd + summary.estimated_cost_usd
    );
    assert_eq!(summary.by_model.len(), 3);
    let _ = std::fs::remove_file(path);
}
