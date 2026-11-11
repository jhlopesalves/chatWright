//! Shared in-memory databases and provider-free fixtures for persistence tests.

use crate::db::{
    finish_message, start_chat, AppResult, Conversation, Db, Message, MessageOutcome,
    StartChatInput,
};
use rusqlite::Connection;
use serde_json::json;
use std::sync::Mutex;

pub(super) fn memory_database() -> Db {
    let mut connection = Connection::open_in_memory().unwrap();
    connection.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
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
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/migrations/008_search.sql"
        )),
    ] {
        connection.execute_batch(migration).unwrap();
    }
    super::connection::migrate_attachment_extractions(&mut connection).unwrap();
    connection
        .execute_batch(include_str!("../../migrations/010_tool_runs.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../../migrations/011_request_surfaces.sql"))
        .unwrap();
    connection
        .execute_batch(include_str!("../../migrations/012_explainers.sql"))
        .unwrap();
    super::connection::migrate_message_identity(&mut connection).unwrap();
    Mutex::new(connection)
}

pub(super) fn fixture_chat(db: &Db) -> Conversation {
    start_chat(
        db,
        StartChatInput {
            assistant_id: None,
            folder_id: None,
            provider_id: "openrouter".into(),
            model_id: "fixture".into(),
            generation_settings: json!({}),
            web_mode: "off".into(),
        },
        "Initial message",
    )
    .unwrap()
    .conversation
}

pub(super) fn web_fixture(provider: &str) -> crate::web::WebResult {
    use crate::web::{Citation, WebActivity, WebCost, WebResult, WebSource};
    WebResult {
        enabled: true,
        used: true,
        search_calls: Some(1),
        fetch_calls: Some(1),
        sources: vec![
            WebSource {
                id: "s1".into(),
                url: "https://example.org/current?version=1".into(),
                title: "Current documentation".into(),
                position: 0,
                cited: true,
            },
            WebSource {
                id: "s2".into(),
                url: "https://example.org/consulted".into(),
                title: "Documentation with an unpositioned citation".into(),
                position: 1,
                cited: true,
            },
            WebSource {
                id: "s3".into(),
                url: "https://example.org/other".into(),
                title: "Other consulted documentation".into(),
                position: 2,
                cited: false,
            },
        ],
        citations: vec![
            Citation {
                source_id: "s1".into(),
                start_index: Some(0),
                end_index: Some(4),
                position: 0,
                index_unit: "unicode-scalar".into(),
            },
            Citation {
                source_id: "s1".into(),
                start_index: Some(6),
                end_index: Some(7),
                position: 1,
                index_unit: "unicode-scalar".into(),
            },
            Citation {
                source_id: "s2".into(),
                start_index: None,
                end_index: None,
                position: 2,
                index_unit: "unicode-scalar".into(),
            },
        ],
        activity: vec![
            WebActivity {
                provider_id: provider.into(),
                action: "search".into(),
                engine: Some("exa".into()),
                query: Some("current documentation".into()),
                url: None,
                tool_call_id: Some("search-1".into()),
                sequence: 0,
            },
            WebActivity {
                provider_id: provider.into(),
                action: "open_page".into(),
                engine: None,
                query: None,
                url: Some("https://example.org/current?version=1".into()),
                tool_call_id: Some("read-1".into()),
                sequence: 1,
            },
        ],
        warning: Some("One citation had no reliable span".into()),
        cost: WebCost {
            estimated_cost_usd: Some(0.01),
            cost_source: Some("local-estimate".into()),
            pricing_snapshot: Some(json!({"verifiedAt":"2026-10-04","usdPerSearch":0.01})),
            ..Default::default()
        },
    }
}

pub(super) fn finish_web(
    database: &Db,
    message: &Message,
    status: &str,
    web: &crate::web::WebResult,
    reported: Option<f64>,
    estimated: Option<f64>,
) -> AppResult<()> {
    let accounting = crate::cost::Accounting {
        cached_input_tokens: Some(0),
        cache_write_input_tokens: Some(0),
        total_tokens: Some(14),
        service_tier: Some("default".into()),
        reported_cost_usd: reported,
        estimated_cost_usd: estimated,
        cost_source: reported
            .map(|_| "provider-reported".into())
            .or_else(|| estimated.map(|_| "local-estimate".into())),
        pricing_snapshot: estimated.map(|_| json!({"modelAndWebHistoricalEstimate":true})),
    };
    finish_message(
        database,
        &message.id,
        MessageOutcome {
            content: "Café 🌍𐐀 **documented**",
            status,
            model: None,
            prompt_tokens: Some(10),
            completion_tokens: Some(4),
            reasoning_tokens: Some(1),
            cost_usd: reported.or(estimated),
            request_id: Some("response-1"),
            error: (status != "complete").then_some("Interrupted after web activity"),
            provider_state: Some("[]"),
            accounting: Some(&accounting),
            web: Some(web),
        },
    )
}
