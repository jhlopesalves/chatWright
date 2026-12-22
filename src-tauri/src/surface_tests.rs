//! Surface tests use isolated databases and the production local executors only.
use crate::{
    db,
    generation::{RequestMode, RequestPolicy},
    surface_tools,
    surfaces::{SurfaceKind, SurfacePayload},
    tools::{ToolCall, ToolContext, ToolRunStatus},
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::watch;

fn chart(kind: &str) -> Value {
    json!({"type":kind,"title":"Observed values","description":null,"xLabel":"Condition","series":[{"label":"Count","valueFormat":"integer"}],"data":[{"x":if kind=="scatter"{json!(1)}else{json!("A")},"values":[2]},{"x":if kind=="scatter"{json!(2)}else{json!("B")},"values":[4]}]})
}
fn graph(kind: &str) -> Value {
    json!({"type":kind,"title":"Processing","description":null,"nodes":[{"id":"a","label":"Read","description":null,"role":null},{"id":"b","label":"Analyse","description":null,"role":null}],"edges":[{"from":"a","to":"b","label":null,"role":null}]})
}
fn activity(multiple: bool) -> Value {
    let mut v = json!({"kind":"checkpoint","title":"Ownership checkpoint","prompt":"Who owns the value?","answerType":if multiple{"multiple_choice"}else{"short_text"},"hints":["Follow the move.","Inspect the final binding."]});
    if multiple {
        v["choices"] = json!([{"id":"A","label":"main"},{"id":"B","label":"process"}]);
    }
    v
}
fn parses(kind: SurfaceKind, v: &Value) -> bool {
    SurfacePayload::parse(kind, &v.to_string()).is_ok()
}
#[test]
fn charts_validate_all_types_mappings_bounds_and_finite_numbers() {
    for kind in ["bar", "line", "scatter", "pie"] {
        assert!(parses(SurfaceKind::Chart, &chart(kind)));
    }
    let mut v = chart("line");
    v["series"]
        .as_array_mut()
        .unwrap()
        .push(json!({"label":"Other","valueFormat":"raw"}));
    for row in v["data"].as_array_mut().unwrap() {
        row["values"].as_array_mut().unwrap().push(json!(3));
    }
    assert!(parses(SurfaceKind::Chart, &v));
    for v in [
        {
            let mut v = chart("bar");
            v["data"] = json!(vec![v["data"][0].clone(); 251]);
            v
        },
        {
            let mut v = chart("bar");
            v["series"] = json!(vec![v["series"][0].clone(); 7]);
            v
        },
        {
            let mut v = chart("bar");
            v["data"][0]["values"] = json!(["not numeric"]);
            v
        },
        {
            let mut v = chart("bar");
            v["data"][0]["invalidKey"] = json!(5);
            v
        },
        {
            let mut v = chart("scatter");
            v["data"][0]["x"] = json!("text");
            v
        },
        {
            let mut v = chart("pie");
            v["data"][0]["values"] = json!([-1]);
            v
        },
        {
            let mut v = chart("bar");
            v["style"] = json!("color:red");
            v
        },
    ] {
        assert!(!parses(SurfaceKind::Chart, &v), "{v}");
    }
    for number in ["NaN", "Infinity", "1e999"] {
        let raw = chart("bar")
            .to_string()
            .replacen("[2]", &format!("[{number}]"), 1);
        assert!(SurfacePayload::parse(SurfaceKind::Chart, &raw).is_err());
    }
    assert!(SurfacePayload::parse(SurfaceKind::Chart, &" ".repeat(262145)).is_err());
    let mut v = chart("bar");
    v["data"][0]["x"] = json!({"nested":"data"});
    assert!(!parses(SurfaceKind::Chart, &v));
}
#[test]
fn diagrams_validate_graph_integrity_cycles_timeline_and_bounds() {
    for kind in ["flow", "hierarchy"] {
        assert!(parses(SurfaceKind::Diagram, &graph(kind)));
    }
    assert!(parses(
        SurfaceKind::Diagram,
        &json!({"type":"timeline","title":"Stages","description":null,"events":[{"id":"first","label":"Begin","detail":null,"order":0}]})
    ));
    for kind in ["flow", "hierarchy"] {
        let mut v = graph(kind);
        v["edges"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from":"b","to":"a","label":null}));
        assert_eq!(parses(SurfaceKind::Diagram, &v), kind == "flow");
    }
    for v in [
        {
            let mut v = graph("flow");
            v["edges"][0]["to"] = json!("missing");
            v
        },
        {
            let mut v = graph("flow");
            v["nodes"][1]["id"] = json!("a");
            v
        },
        {
            let mut v = graph("flow");
            v["nodes"] = json!(vec![v["nodes"][0].clone(); 41]);
            v
        },
        {
            let mut v = graph("flow");
            v["edges"] = json!(vec![v["edges"][0].clone(); 81]);
            v
        },
        {
            let mut v = graph("flow");
            v["nodes"][0]["label"] = json!("x".repeat(161));
            v
        },
        {
            let mut v = graph("flow");
            v["nodes"][0]["x"] = json!(0);
            v
        },
    ] {
        assert!(!parses(SurfaceKind::Diagram, &v));
    }
}
#[test]
fn activities_reject_hidden_keys_invalid_choices_and_excess_hints() {
    for multiple in [false, true] {
        assert!(parses(SurfaceKind::LearningActivity, &activity(multiple)));
    }
    for key in ["correctAnswer", "solution", "gradingKey", "reasoning"] {
        let mut v = activity(true);
        v[key] = json!("secret");
        assert!(!parses(SurfaceKind::LearningActivity, &v));
    }
    for size in [0, 1, 7] {
        let mut v = activity(true);
        v["choices"] = json!(vec![v["choices"][0].clone(); size]);
        assert!(!parses(SurfaceKind::LearningActivity, &v));
    }
    let mut v = activity(false);
    v["choices"] = json!([]);
    assert!(!parses(SurfaceKind::LearningActivity, &v));
    let mut v = activity(false);
    v["hints"] = json!(["1", "2", "3", "4"]);
    assert!(!parses(SurfaceKind::LearningActivity, &v));
}
#[tokio::test]
async fn production_tools_persist_idempotently_hydrate_branch_cascade_and_preserve_partial_work() {
    let root = std::env::temp_dir().join(format!("personal-chat-surfaces-{}", db::new_id()));
    let db = Arc::new(db::open(&root.join("test.sqlite3")).unwrap());
    let input = db::StartChatInput {
        assistant_id: None,
        folder_id: None,
        provider_id: "openai".into(),
        model_id: "gpt-4o".into(),
        generation_settings: json!({}),
        web_mode: "auto".into(),
    };
    let started = db::start_chat_with_request(
        &db,
        input,
        "Explain ownership",
        &[],
        &[RequestMode::Study, RequestMode::Visual],
        || Ok(()),
    )
    .unwrap();
    let reply = db::insert_message(
        &db,
        &started.conversation.id,
        "assistant",
        "Try the checkpoint",
        "partial",
        Some("openai"),
        Some("gpt-4o"),
    )
    .unwrap();
    let registry = surface_tools::registry(db.clone()).unwrap();
    assert!(registry
        .select(&RequestPolicy::default().tools())
        .unwrap()
        .is_empty());
    assert_eq!(
        registry
            .select(
                &RequestPolicy {
                    study: true,
                    visual: true
                }
                .tools()
            )
            .unwrap()
            .definitions()
            .len(),
        4
    );
    assert_eq!(
        registry
            .select(
                &RequestPolicy {
                    study: true,
                    visual: false
                }
                .tools()
            )
            .unwrap()
            .definitions()[0]
            .name,
        "present_learning_activity"
    );
    let (_tx, rx) = watch::channel(false);
    let mut first = None;
    for (seq, kind, value) in [
        (0, SurfaceKind::Chart, chart("bar")),
        (1, SurfaceKind::Diagram, graph("flow")),
        (2, SurfaceKind::Chart, chart("pie")),
        (3, SurfaceKind::Chart, chart("scatter")),
        (4, SurfaceKind::LearningActivity, activity(false)),
        (5, SurfaceKind::LearningActivity, activity(true)),
    ] {
        let call = ToolCall::parse(
            format!("c{seq}"),
            kind.tool().into(),
            &json!({"spec":value}).to_string(),
        )
        .unwrap();
        let run = db::request_tool_run(&db, &reply.id, &call, seq, None).unwrap();
        let context = ToolContext {
            conversation_id: started.conversation.id.clone(),
            message_id: reply.id.clone(),
            run_id: Some(run.clone()),
            permitted_attachment_ids: vec![],
            cancel: rx.clone(),
        };
        let result = registry.execute(&call, &context).await.unwrap();
        assert_eq!(result.is_error, seq == 3, "{:?}", result.output);
        if seq == 0 {
            let again = registry.execute(&call, &context).await.unwrap();
            assert_eq!(again.output, result.output);
            first = Some(result.output["surfaceId"].as_str().unwrap().to_owned());
        }
        db::update_tool_run(
            &db,
            &run,
            if result.is_error {
                ToolRunStatus::Failed
            } else {
                ToolRunStatus::Complete
            },
            Some(&result),
            None,
        )
        .unwrap();
        assert!(result.output.to_string().len() < 200);
    }
    let history = db::list_messages(&db, &started.conversation.id).unwrap();
    assert_eq!(
        history[0].request_modes,
        [RequestMode::Study, RequestMode::Visual]
    );
    assert_eq!(history[1].surfaces.len(), 5);
    // Interrupted prose is not reliable context, but a validated persisted
    // activity must remain available for the learner's next feedback turn.
    for body in [
        crate::providers::openai::build_request(&started.conversation, None, "", &history),
        crate::providers::openrouter::build_request(
            &started.conversation,
            None,
            "",
            &history,
            None,
        ),
    ] {
        let body = body.to_string();
        assert!(body.contains("Who owns the value?"));
        assert!(!body.contains("Try the checkpoint"));
    }
    let activity_id = history[1].surfaces[3].id.clone();
    db::validate_activity_source(&db, &started.conversation.id, &activity_id).unwrap();
    let answer = db::insert_user_request(
        &db,
        &started.conversation.id,
        "Answer to checkpoint: process",
        &[],
        &[RequestMode::Study],
        true,
    )
    .unwrap();
    assert!(answer.study_response);
    db::with_db(&db, |c| {
        c.execute(
            "UPDATE messages SET status='complete' WHERE id=?1",
            [&reply.id],
        )?;
        Ok(())
    })
    .unwrap();
    let branch = db::branch_conversation(&db, &started.conversation.id, &answer.id).unwrap();
    let copied = db::list_messages(&db, &branch.id).unwrap();
    assert_eq!(copied[1].surfaces.len(), 5);
    assert_eq!(copied[0].request_modes, history[0].request_modes);
    assert!(copied[2].study_response);
    assert_ne!(copied[1].surfaces[0].id, first.unwrap());
    assert_eq!(
        serde_json::to_value(&copied[1].surfaces[0]).unwrap()["payload"],
        serde_json::to_value(&history[1].surfaces[0]).unwrap()["payload"]
    );
    let context = crate::providers::surface_context(&copied[1]).unwrap();
    assert!(context.contains("Who owns the value?"));
    db::with_db(&db, |c| {
        c.execute(
            "UPDATE message_surfaces SET payload_json='{}' WHERE id=?1",
            [&copied[1].surfaces[0].id],
        )?;
        assert!(c
            .execute(
                "INSERT INTO message_request_modes VALUES (?1,'unknown',0)",
                [&copied[0].id]
            )
            .is_err());
        Ok(())
    })
    .unwrap();
    let invalid = db::list_messages(&db, &branch.id).unwrap();
    assert_eq!(
        serde_json::to_value(&invalid[1].surfaces[0]).unwrap()["invalid"],
        true
    );
    db::delete_conversation(&db, &started.conversation.id).unwrap();
    assert_eq!(
        db::list_messages(&db, &branch.id).unwrap()[1]
            .surfaces
            .len(),
        5
    );
    db::delete_conversation(&db, &branch.id).unwrap();
    db::with_db(&db, |c| {
        for table in ["message_surfaces", "message_request_modes"] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
        }
        assert_eq!(
            c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                .get::<_, i64>(
                0
            ))?,
            0
        );
        Ok(())
    })
    .unwrap();
    drop(registry);
    drop(db);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn actual_version_10_schema_snapshot_migrates_without_rewriting_data_and_reopens() {
    let root = std::env::temp_dir().join(format!("personal-chat-v10-snapshot-{}", db::new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("test.sqlite3");
    let old = rusqlite::Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../../tests/fixtures/schema-v10.sql"))
        .unwrap();
    old.execute_batch("INSERT INTO conversations(id,title,provider_id,model_id,generation_settings,created_at,updated_at) VALUES ('c','Historical','openai','gpt-4o','{}','2026-10-01','2026-10-01'); INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES ('m','c','user','Exact prior text','complete','2026-10-01'); DROP TRIGGER attachment_search_update;").unwrap();
    drop(old);
    for _ in 0..2 {
        let database = db::open(&path).unwrap();
        let messages = db::list_messages(&database, "c").unwrap();
        assert_eq!(messages[0].content, "Exact prior text");
        assert!(messages[0].request_modes.is_empty());
        assert!(messages[0].surfaces.is_empty());
        db::with_db(&database, |c| {
            assert_eq!(
                c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
                13
            );
            assert_eq!(
                c.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r
                    .get::<_, i64>(
                    0
                ))?,
                0
            );
            Ok(())
        })
        .unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}
