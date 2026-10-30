use crate::db::{
    create_conversation, delete_assistant_with_conversations, delete_folder, finish_message,
    get_assistant, get_conversation, insert_message, list_conversations, list_messages, new_id,
    now, open, save_assistant, save_folder, set_setting, setting, start_chat, update_conversation,
    usage, with_db, AssistantInput, ConversationPatch, MessageOutcome, StartChatInput,
};
use rusqlite::params;
use serde_json::json;

#[test]
fn durable_chat_and_folder_lifecycle() {
    let path = std::env::temp_dir().join(format!("personal-chat-test-{}.sqlite3", new_id()));
    {
        let database = open(&path).unwrap();
        set_setting(&database, "personal_instructions", "Be concise").unwrap();
        let assistant = save_assistant(
            &database,
            AssistantInput {
                id: None,
                name: "SQL Tutor".into(),
                description: String::new(),
                avatar: String::new(),
                instructions: "Give hints".into(),
                provider_id: "openrouter".into(),
                model_id: "example/model".into(),
                generation_settings: json!({"temperature":0.4}),
            },
        )
        .unwrap();
        let folder = save_folder(&database, None, "Studies".into()).unwrap();
        let conversation = create_conversation(&database, Some(&assistant.id), None).unwrap();
        assert_eq!(conversation.generation_settings["temperature"], 0.4);
        update_conversation(
            &database,
            &conversation.id,
            ConversationPatch {
                title: Some("Joins".into()),
                folder_id: Some(Some(folder.id.clone())),
                pinned: Some(true),
                archived: None,
                provider_id: None,
                model_id: Some("other/model".into()),
                generation_settings: Some(json!({})),
                web_mode: None,
            },
        )
        .unwrap();
        let user = insert_message(
            &database,
            &conversation.id,
            "user",
            "How?",
            "complete",
            None,
            None,
        )
        .unwrap();
        let response = insert_message(
            &database,
            &conversation.id,
            "assistant",
            "Use a join",
            "partial",
            Some("openrouter"),
            Some("other/model"),
        )
        .unwrap();
        let accounting = crate::cost::Accounting {
            cached_input_tokens: Some(2),
            cache_write_input_tokens: Some(1),
            total_tokens: Some(15),
            service_tier: None,
            reported_cost_usd: Some(0.001),
            estimated_cost_usd: None,
            cost_source: Some("provider-reported".into()),
            pricing_snapshot: None,
        };
        finish_message(
            &database,
            &response.id,
            MessageOutcome {
                content: "Use a join",
                status: "complete",
                model: None,
                prompt_tokens: Some(10),
                completion_tokens: Some(5),
                reasoning_tokens: None,
                cost_usd: Some(0.001),
                request_id: Some("gen-1"),
                error: None,
                provider_state: None,
                accounting: Some(&accounting),
                web: None,
            },
        )
        .unwrap();
        assert_eq!(
            list_messages(&database, &conversation.id).unwrap()[0].id,
            user.id
        );
        delete_folder(&database, &folder.id).unwrap();
        assert!(get_conversation(&database, &conversation.id)
            .unwrap()
            .folder_id
            .is_none());
    }
    {
        let database = open(&path).unwrap();
        assert_eq!(
            setting(&database, "personal_instructions")
                .unwrap()
                .as_deref(),
            Some("Be concise")
        );
        let conversations = list_conversations(&database).unwrap();
        assert_eq!(conversations[0].title, "Joins");
        assert_eq!(conversations[0].model_id, "other/model");
        assert_eq!(
            list_messages(&database, &conversations[0].id)
                .unwrap()
                .len(),
            2
        );
        let totals = usage(
            &database,
            "conversation",
            Some(&conversations[0].id),
            None,
            None,
        )
        .unwrap();
        assert_eq!(totals.completion_tokens, 5);
        assert_eq!(totals.prompt_tokens, 10);
        assert_eq!(totals.cached_input_tokens, 2);
        assert_eq!(totals.cache_write_input_tokens, 1);
        assert_eq!(totals.by_model[0].cached_input_tokens, 2);
        assert_eq!(totals.by_model[0].cache_write_input_tokens, 1);
        assert!((totals.cost_usd - 0.001).abs() < 0.000001);
        assert_eq!(totals.reported_cost_usd, 0.001);
        let response = &list_messages(&database, &conversations[0].id).unwrap()[1];
        assert_eq!(response.cached_input_tokens, Some(2));
        assert_eq!(response.cache_write_input_tokens, Some(1));
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn ordinary_and_assistant_conversations_keep_independent_defaults() {
    let path = std::env::temp_dir().join(format!("personal-chat-routes-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let assistant = save_assistant(
        &database,
        AssistantInput {
            id: None,
            name: "Tutor".into(),
            description: String::new(),
            avatar: String::new(),
            instructions: "Hints".into(),
            provider_id: "openai".into(),
            model_id: "gpt-5.1".into(),
            generation_settings: json!({"reasoning":{"effort":"high"}}),
        },
    )
    .unwrap();
    let specialised = create_conversation(&database, Some(&assistant.id), None).unwrap();
    assert_eq!(specialised.provider_id, "openai");
    assert_eq!(
        specialised.generation_settings["reasoning"]["effort"],
        "high"
    );
    let ordinary =
        create_conversation(&database, None, Some(("openrouter", "route/model"))).unwrap();
    assert!(ordinary.assistant_id.is_none());
    assert_eq!(ordinary.provider_id, "openrouter");
    update_conversation(
        &database,
        &specialised.id,
        ConversationPatch {
            title: None,
            folder_id: None,
            pinned: None,
            archived: None,
            provider_id: Some("openrouter".into()),
            model_id: Some("other".into()),
            generation_settings: Some(json!({})),
            web_mode: None,
        },
    )
    .unwrap();
    assert_eq!(
        get_assistant(&database, &assistant.id).unwrap().model_id,
        "gpt-5.1"
    );
    for (conversation, provider, cost) in [
        (&ordinary, "openrouter", Some(0.02)),
        (&specialised, "openai", None),
    ] {
        let message = insert_message(
            &database,
            &conversation.id,
            "assistant",
            "Reply",
            "partial",
            Some(provider),
            Some("same"),
        )
        .unwrap();
        finish_message(
            &database,
            &message.id,
            MessageOutcome {
                content: "Reply",
                status: "complete",
                model: None,
                prompt_tokens: Some(4),
                completion_tokens: Some(2),
                reasoning_tokens: None,
                cost_usd: cost,
                request_id: None,
                error: None,
                provider_state: None,
                accounting: None,
                web: None,
            },
        )
        .unwrap();
        if let Some(cost) = cost {
            with_db(&database, |c| {
                    c.execute("UPDATE messages SET reported_cost_usd=?2,cost_source='provider-reported' WHERE id=?1", params![message.id,cost])?;
                    Ok(())
                }).unwrap();
        }
    }
    let totals = usage(
        &database,
        "month",
        None,
        Some("2000-01-01T00:00:00Z"),
        Some(&now()),
    )
    .unwrap();
    assert_eq!(totals.by_model.len(), 2);
    assert_eq!(totals.unknown_cost_count, 1);
    assert!((totals.cost_usd - 0.02).abs() < 0.00001);
    let _ = std::fs::remove_file(path);
}

#[test]
fn folder_patch_distinguishes_omission_assignment_and_removal() {
    let omitted: ConversationPatch = serde_json::from_value(json!({"title":"Renamed"})).unwrap();
    assert_eq!(omitted.folder_id, None);
    let assigned: ConversationPatch = serde_json::from_value(json!({"folderId":"folder"})).unwrap();
    assert_eq!(assigned.folder_id, Some(Some("folder".into())));
    let removed: ConversationPatch = serde_json::from_value(json!({"folderId":null})).unwrap();
    assert_eq!(removed.folder_id, Some(None));
    let path = std::env::temp_dir().join(format!("personal-chat-folder-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let folder = save_folder(&database, None, "University".into()).unwrap();
    let chat = create_conversation(&database, None, Some(("openrouter", "model"))).unwrap();
    update_conversation(
        &database,
        &chat.id,
        serde_json::from_value(json!({"folderId":folder.id})).unwrap(),
    )
    .unwrap();
    assert_eq!(
        get_conversation(&database, &chat.id).unwrap().folder_id,
        Some(folder.id)
    );
    update_conversation(&database, &chat.id, omitted).unwrap();
    assert!(get_conversation(&database, &chat.id)
        .unwrap()
        .folder_id
        .is_some());
    update_conversation(&database, &chat.id, removed).unwrap();
    assert!(get_conversation(&database, &chat.id)
        .unwrap()
        .folder_id
        .is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn destructive_assistant_delete_and_pending_start_are_explicit() {
    let path = std::env::temp_dir().join(format!("personal-chat-start-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let assistant = save_assistant(
        &database,
        AssistantInput {
            id: None,
            name: "Tutor".into(),
            description: String::new(),
            avatar: String::new(),
            instructions: "Hints".into(),
            provider_id: "openrouter".into(),
            model_id: "model".into(),
            generation_settings: json!({}),
        },
    )
    .unwrap();
    assert!(list_conversations(&database).unwrap().is_empty());
    let invalid = StartChatInput {
        assistant_id: Some(assistant.id.clone()),
        folder_id: Some("missing".into()),
        provider_id: "openrouter".into(),
        model_id: "model".into(),
        generation_settings: json!({}),
        web_mode: "off".into(),
    };
    assert!(start_chat(&database, invalid, "First message").is_err());
    assert!(list_conversations(&database).unwrap().is_empty());
    let started = start_chat(
        &database,
        StartChatInput {
            assistant_id: Some(assistant.id.clone()),
            folder_id: None,
            provider_id: "openrouter".into(),
            model_id: "model".into(),
            generation_settings: json!({"temperature":0.4}),
            web_mode: "off".into(),
        },
        "First message",
    )
    .unwrap();
    assert_eq!(started.conversation.title, "First message");
    assert_eq!(started.user.content, "First message");
    assert_eq!(
        list_messages(&database, &started.conversation.id)
            .unwrap()
            .len(),
        1
    );
    delete_assistant_with_conversations(&database, &assistant.id).unwrap();
    assert!(list_conversations(&database).unwrap().is_empty());
    assert!(list_messages(&database, &started.conversation.id)
        .unwrap()
        .is_empty());
    let _ = std::fs::remove_file(path);
}
