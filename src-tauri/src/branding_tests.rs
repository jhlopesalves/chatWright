//! The visible rename must not create a different data or webview profile.

use crate::{attachments, db};
use serde_json::json;
use std::path::{Path, PathBuf};
use tauri::{test::MockRuntime, Manager};

const LEGACY_IDENTIFIER: &str = "dev.jhonatan.personalchat";
const DATABASE: &str = "personal-chat.sqlite3";
const ATTACHMENT_TEXT: &[u8] = b"Persisted attachment from before the ChatWright rename.\n";

fn app(product: &str, fixture: Option<&Path>) -> tauri::App<MockRuntime> {
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    *context.config_mut() = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    context.config_mut().product_name = Some(product.into());
    if let Some(path) = fixture {
        context.config_mut().app.app_directories_override = Some(
            tauri::utils::config::AppDirectoriesOverride::Root(path.into()),
        );
    }
    tauri::test::mock_builder().build(context).unwrap()
}

#[test]
fn visible_rename_preserves_tauri_data_and_webview_directories() {
    let production: tauri::Config =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    assert_eq!(production.product_name.as_deref(), Some("ChatWright"));
    assert_eq!(production.identifier, LEGACY_IDENTIFIER);
    assert!(production.app.app_directories_override.is_none());
    assert_eq!(production.app.windows[0].title, "ChatWright");
    // Resolve the real platform paths, but never open or create anything there.
    let old = app("Personal Chat", None);
    let renamed = app("ChatWright", None);
    assert_eq!(
        old.path().app_data_dir().unwrap(),
        renamed.path().app_data_dir().unwrap()
    );
    assert_eq!(
        old.path().app_local_data_dir().unwrap(),
        renamed.path().app_local_data_dir().unwrap()
    );
    assert_eq!(
        old.path().app_config_dir().unwrap(),
        renamed.path().app_config_dir().unwrap()
    );
    assert_eq!(
        old.path().app_cache_dir().unwrap(),
        renamed.path().app_cache_dir().unwrap()
    );
    assert!(renamed
        .path()
        .app_data_dir()
        .unwrap()
        .ends_with(LEGACY_IDENTIFIER));
    let startup = include_str!("lib.rs");
    assert!(startup.contains("app.path().app_data_dir()?"));
    assert!(startup.contains("dir.join(\"personal-chat.sqlite3\")"));
    assert!(startup.contains("dir.join(\"attachments\")"));
}

#[test]
fn renamed_app_reopens_legacy_fixture_without_losing_saved_state() {
    // Optional export is only for the native smoke test, under an unused temp root.
    // Never redirect this test to the user's actual data directory.
    let export = std::env::var_os("CHATWRIGHT_FIXTURE_ROOT").map(PathBuf::from);
    let root = export.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("chatwright-identity-{}", db::new_id()))
    });
    assert!(root.is_absolute() && root.starts_with(std::env::temp_dir()));
    let directory = root.join("data").join(LEGACY_IDENTIFIER);
    assert!(
        !directory.exists(),
        "fixture must not overwrite existing data"
    );
    let old = app("Personal Chat", Some(&directory));
    let old_path = old.path().app_data_dir().unwrap();
    let conversation_id;
    let attachment_id;
    {
        let database = db::open(&old_path.join(DATABASE)).unwrap();
        db::save_settings(
            &database,
            "Existing research instructions",
            Some(17.5),
            Some("synthetic-not-a-valid-router-key"),
            Some("synthetic-not-a-valid-openai-key"),
            &crate::web::WebSettings::default(),
        )
        .unwrap();
        let assistant = db::save_assistant(
            &database,
            db::AssistantInput {
                id: None,
                name: "Legacy researcher".into(),
                description: "Persisted assistant".into(),
                avatar: String::new(),
                instructions: "Retain source context".into(),
                provider_id: "openrouter".into(),
                model_id: "fixture/legacy-model".into(),
                generation_settings: json!({"temperature": 0.4}),
            },
        )
        .unwrap();
        let folder = db::save_folder(&database, None, "Legacy research".into()).unwrap();
        let conversation = db::create_conversation(&database, Some(&assistant.id), None).unwrap();
        conversation_id = conversation.id.clone();
        db::update_conversation(
            &database,
            &conversation.id,
            db::ConversationPatch {
                title: Some("Legacy conversation".into()),
                folder_id: Some(Some(folder.id)),
                pinned: Some(true),
                archived: None,
                provider_id: None,
                model_id: None,
                generation_settings: None,
                web_mode: None,
            },
        )
        .unwrap();
        db::replace_models(
            &database,
            "openrouter",
            &[db::Model {
                provider_id: "openrouter".into(),
                id: "fixture/legacy-model".into(),
                name: "Offline fixture model".into(),
                context_length: Some(32768),
                prompt_price: Some("0".into()),
                completion_price: Some("0".into()),
                supported_parameters: vec![],
                reasoning: None,
                responses_compatible: None,
                fetched_at: db::now(),
                metadata: json!({"architecture":{"modality":"text->text"}}),
            }],
        )
        .unwrap();
        // Both synthetic keys have a fresh cached catalogue, so native startup
        // has no reason to attempt its normal automatic provider refresh.
        db::replace_models(
            &database,
            "openai",
            &[db::Model {
                provider_id: "openai".into(),
                id: "gpt-4.1".into(),
                name: "Offline OpenAI fixture".into(),
                context_length: Some(32768),
                prompt_price: None,
                completion_price: None,
                supported_parameters: vec![],
                reasoning: None,
                responses_compatible: None,
                fetched_at: db::now(),
                metadata: json!({}),
            }],
        )
        .unwrap();
        let store = attachments::Store::new(old_path.join("attachments")).unwrap();
        attachment_id = store
            .begin("legacy-notes.txt".into(), ATTACHMENT_TEXT.len() as u64)
            .unwrap();
        store.append(&attachment_id, ATTACHMENT_TEXT).unwrap();
        store.finish(&database, &attachment_id).unwrap();
        db::insert_user_message(
            &database,
            &conversation.id,
            "Existing question with an attachment.",
            std::slice::from_ref(&attachment_id),
        )
        .unwrap();
        let reply = db::insert_message(
            &database,
            &conversation.id,
            "assistant",
            "Existing reply retained after the visible rename.",
            "complete",
            Some("openrouter"),
            Some("fixture/legacy-model"),
        )
        .unwrap();
        db::with_db(&database, |connection| {
            connection.execute("UPDATE messages SET prompt_tokens=12,completion_tokens=8,reported_cost_usd=0.004,cost_source='provider-reported' WHERE id=?1", [&reply.id])?;
            Ok(())
        }).unwrap();
    }
    drop(old);
    let renamed = app("ChatWright", Some(&directory));
    let new_path = renamed.path().app_data_dir().unwrap();
    assert_eq!(old_path, new_path);
    let database = db::open(&new_path.join(DATABASE)).unwrap();
    let store = attachments::Store::new(new_path.join("attachments")).unwrap();
    store.startup_cleanup(&database).unwrap();
    assert_eq!(db::list_conversations(&database).unwrap().len(), 1);
    assert_eq!(
        db::list_assistants(&database).unwrap()[0].name,
        "Legacy researcher"
    );
    assert_eq!(
        db::list_folders(&database).unwrap()[0].name,
        "Legacy research"
    );
    assert_eq!(
        db::get_conversation(&database, &conversation_id)
            .unwrap()
            .title,
        "Legacy conversation"
    );
    let messages = db::list_messages(&database, &conversation_id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].attachments[0].id, attachment_id);
    assert_eq!(
        messages[1].content,
        "Existing reply retained after the visible rename."
    );
    assert_eq!(
        store
            .read(&attachments::get(&database, &attachment_id).unwrap())
            .unwrap(),
        ATTACHMENT_TEXT
    );
    assert_eq!(
        db::setting(&database, "personal_instructions")
            .unwrap()
            .as_deref(),
        Some("Existing research instructions")
    );
    assert_eq!(
        db::setting(&database, "monthly_budget").unwrap().as_deref(),
        Some("17.5")
    );
    assert_eq!(
        db::setting(&database, "openrouter_api_key")
            .unwrap()
            .as_deref(),
        Some("synthetic-not-a-valid-router-key")
    );
    assert_eq!(
        db::setting(&database, "openai_api_key").unwrap().as_deref(),
        Some("synthetic-not-a-valid-openai-key")
    );
    assert_eq!(
        db::usage(
            &database,
            "conversation",
            Some(&conversation_id),
            None,
            None
        )
        .unwrap()
        .reported_cost_usd,
        0.004
    );
    db::with_db(&database, |connection| {
        assert_eq!(
            connection.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0))?,
            "ok"
        );
        assert_eq!(
            connection.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                row.get::<_, i64>(0)
            })?,
            0
        );
        assert_eq!(
            connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))?,
            13
        );
        Ok(())
    })
    .unwrap();
    drop(database);
    drop(renamed);
    if export.is_some() {
        std::fs::write(
            root.join("fixture.json"),
            serde_json::to_vec_pretty(&json!({
                "conversationId": conversation_id, "attachmentId": attachment_id,
                "database": directory.join(DATABASE), "identifier": LEGACY_IDENTIFIER,
                "synthetic": true
            }))
            .unwrap(),
        )
        .unwrap();
    } else {
        std::fs::remove_dir_all(root).unwrap();
    }
}
