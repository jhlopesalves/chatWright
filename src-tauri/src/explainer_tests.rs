//! Offline acceptance coverage for semantic explainers and schema-11 upgrades.
use crate::{
    db,
    generation::RequestPolicy,
    surface_tools,
    surfaces::{SurfaceKind, SurfacePayload},
    tools::{ToolCall, ToolContext, ToolRunStatus},
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::watch;

fn fixture(name: &str) -> Value {
    serde_json::from_str(match name {
        "sequence" => include_str!("../../tests/fixtures/rust-array-explainer.json"),
        "comparison" => include_str!("../../tests/fixtures/comparison-explainer.json"),
        "state_board" => include_str!("../../tests/fixtures/ownership-explainer.json"),
        _ => unreachable!(),
    })
    .unwrap()
}
fn parses(v: &Value) -> bool {
    SurfacePayload::parse(SurfaceKind::Explainer, &v.to_string()).is_ok()
}
fn rejects(kind: &str, pointer: &str, value: Value) {
    let mut v = fixture(kind);
    *v.pointer_mut(pointer).unwrap() = value;
    assert!(!parses(&v), "accepted {pointer}: {v}");
}
#[test]
fn sequence_bounds_references_roles_and_ranges_are_validated() {
    let base = fixture("sequence");
    assert!(parses(&base));
    for (pointer, value) in [
        ("/items/1/id", json!("a0")),
        ("/steps/1/pointers/0/targetId", json!("unknown")),
        ("/steps/2/ranges/0/startId", json!("unknown")),
        ("/steps/2/ranges/0/endId", json!("unknown")),
        ("/steps/2/ranges/0/startId", json!("a4")),
        ("/steps/1/itemOverrides/0/id", json!("unknown")),
        ("/items", json!(vec![base["items"][0].clone(); 61])),
        ("/steps", json!(vec![base["steps"][0].clone(); 41])),
        ("/items/0/label", json!("x".repeat(201))),
        ("/items/0/indexLabel", json!("x".repeat(81))),
        ("/items/0/detail", json!("x".repeat(501))),
        ("/steps/0/explanation", json!("x".repeat(1001))),
        ("/items/0/role", json!("rgb(1,2,3)")),
        ("/steps/1/pointers/0/role", json!("bad")),
        ("/steps/2/ranges/0/role", json!("bad")),
        ("/steps/1/itemOverrides/0/role", json!("bad")),
        (
            "/steps/1/pointers",
            json!(vec![base["steps"][1]["pointers"][0].clone(); 7]),
        ),
        (
            "/steps/2/ranges",
            json!(vec![base["steps"][2]["ranges"][0].clone(); 7]),
        ),
        (
            "/steps/1/itemOverrides",
            json!(vec![base["steps"][1]["itemOverrides"][0].clone(); 2]),
        ),
    ] {
        rejects("sequence", pointer, value);
    }
    let mut multiple = base.clone();
    multiple["steps"][1]["pointers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"label":"other","targetId":"a4","role":"target"}));
    multiple["steps"][2]["ranges"]
        .as_array_mut()
        .unwrap()
        .push(json!({"startId":"a0","endId":"a4","label":"all","role":"selected"}));
    assert!(parses(&multiple));
    for field in [
        "x",
        "y",
        "width",
        "height",
        "fontSize",
        "colour",
        "background",
        "CSS",
        "HTML",
        "svg",
        "onclick",
        "component",
        "url",
    ] {
        let mut v = base.clone();
        v["items"][0][field] = json!("untrusted");
        assert!(!parses(&v));
    }
}
#[test]
fn comparisons_validate_panel_item_counts_global_ids_and_roles() {
    let base = fixture("comparison");
    assert!(parses(&base));
    let mut four = base.clone();
    for n in 2..4 {
        let mut panel = base["panels"][0].clone();
        panel["id"] = json!(format!("panel-{n}"));
        for (i, item) in panel["items"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            item["id"] = json!(format!("item-{n}-{i}"));
        }
        four["panels"].as_array_mut().unwrap().push(panel);
    }
    assert!(parses(&four));
    for (path, value) in [
        ("/panels", json!([base["panels"][0]])),
        ("/panels", json!(vec![base["panels"][0].clone(); 5])),
        ("/panels/1/id", base["panels"][0]["id"].clone()),
        (
            "/panels/1/items/0/id",
            base["panels"][0]["items"][0]["id"].clone(),
        ),
        ("/panels/0/items", json!([])),
        (
            "/panels/0/items",
            json!(vec![base["panels"][0]["items"][0].clone(); 21]),
        ),
        ("/panels/0/items/0/role", json!("bad")),
        ("/panels/0/items/0/id", base["panels"][0]["id"].clone()),
    ] {
        rejects("comparison", path, value);
    }
}
#[test]
fn boards_validate_lanes_item_limits_connections_hidden_state_and_roles() {
    let base = fixture("state_board");
    assert!(parses(&base));
    for (path, value) in [
        ("/lanes", json!([])),
        ("/lanes", json!(vec![base["lanes"][0].clone(); 7])),
        (
            "/lanes/0/items",
            json!(vec![base["lanes"][0]["items"][0].clone(); 51]),
        ),
        ("/steps", json!([])),
        ("/steps", json!(vec![base["steps"][0].clone(); 31])),
        ("/steps/0/connections/0/toId", json!("unknown")),
        ("/steps/0/connections/0/fromId", json!("stack")),
        (
            "/steps/0/connections",
            json!(vec![base["steps"][0]["connections"][0].clone(); 51]),
        ),
        ("/lanes/1/id", json!("stack")),
        ("/lanes/1/items/0/id", json!("main-s")),
        ("/steps/0/itemOverrides/0/id", json!("unknown")),
        ("/steps/0/itemOverrides/0/hidden", json!("yes")),
        ("/steps/0/itemOverrides/0/role", json!("bad")),
        ("/steps/0/connections/0/role", json!("bad")),
    ] {
        rejects("state_board", path, value);
    }
    for role in [
        "neutral", "active", "selected", "range", "source", "target", "success", "warning", "muted",
    ] {
        let mut v = base.clone();
        v["lanes"][0]["items"][0]["role"] = json!(role);
        assert!(parses(&v));
    }
}
fn strict(schema: &Value) {
    if let Some(alternatives) = schema["anyOf"].as_array() {
        for s in alternatives {
            strict(s);
        }
        return;
    }
    if schema["type"] == "object" {
        assert_eq!(schema["additionalProperties"], false);
        let p = schema["properties"].as_object().unwrap();
        assert_eq!(p.len(), schema["required"].as_array().unwrap().len());
        for (name, s) in p {
            assert!(schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!(name)));
            strict(s);
        }
    }
    if schema["type"] == "array" {
        strict(&schema["items"]);
    }
}
#[test]
fn mode_selection_strict_adapter_schemas_and_operational_policy() {
    let definitions = surface_tools::definitions();
    let definition = definitions
        .iter()
        .find(|d| d.name == "render_explainer")
        .unwrap();
    strict(&definition.input_schema);
    let role = &definition.input_schema["properties"]["spec"]["anyOf"][0]["properties"]["items"]
        ["items"]["properties"]["role"];
    assert_eq!(
        role["enum"],
        json!([
            "neutral", "active", "selected", "range", "source", "target", "success", "warning",
            "muted", null
        ])
    );
    for (study, visual, expected) in [
        (false, false, 0),
        (true, false, 1),
        (false, true, 3),
        (true, true, 4),
    ] {
        let p = RequestPolicy { study, visual };
        assert_eq!(p.tools().len(), expected);
        assert_eq!(p.tools().contains(&"render_explainer"), visual);
        let tools: Vec<_> = definitions
            .iter()
            .filter(|d| p.tools().contains(&d.name.as_str()))
            .cloned()
            .collect();
        for openai in [true, false] {
            let mut body = if openai {
                json!({"input":[],"instructions":"Existing"})
            } else {
                json!({"messages":[{"role":"system","content":"Existing"}]})
            };
            p.apply(if openai { "openai" } else { "openrouter" }, &mut body);
            if openai {
                crate::providers::openai::add_local_tools(&mut body, &tools);
            } else {
                crate::providers::openrouter::add_local_tools(&mut body, &tools);
            }
            if visual {
                let tool = body["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|t| {
                        if openai {
                            t["name"] == "render_explainer"
                        } else {
                            t["function"]["name"] == "render_explainer"
                        }
                    })
                    .unwrap();
                assert_eq!(
                    if openai {
                        &tool["parameters"]
                    } else {
                        &tool["function"]["parameters"]
                    },
                    &definition.input_schema
                );
                if openai {
                    assert_eq!(tool["strict"], true);
                } else {
                    assert_eq!(body["provider"]["require_parameters"], true);
                }
            }
        }
    }
    let policy = RequestPolicy {
        study: true,
        visual: true,
    }
    .instructions();
    for concept in [
        "quantitative",
        "genuine graphs",
        "render_explainer",
        "indexed sequences",
        "user-controlled steps",
        "sandboxed",
        "Artifact",
        "genuinely exceeds",
        "without repeating",
        "teaching objects",
        "optional",
    ] {
        assert!(policy.contains(concept), "{concept}");
    }
    assert!(RequestPolicy::default().instructions().is_empty());
}

#[tokio::test]
async fn executors_persist_hydrate_copy_and_isolate_explainers_with_shared_visual_budget() {
    let root = std::env::temp_dir().join(format!("personal-chat-c1-{}", db::new_id()));
    let database = Arc::new(db::open(&root.join("test.sqlite3")).unwrap());
    let chat = db::create_conversation(&database, None, Some(("openai", "fixture"))).unwrap();
    let reply = db::insert_message(
        &database,
        &chat.id,
        "assistant",
        "Inspect the array",
        "complete",
        None,
        None,
    )
    .unwrap();
    let registry = surface_tools::registry(database.clone()).unwrap();
    let (_tx, rx) = watch::channel(false);
    let mut first = None;
    for (seq, spec) in [
        fixture("sequence"),
        fixture("state_board"),
        fixture("comparison"),
        fixture("sequence"),
    ]
    .into_iter()
    .enumerate()
    {
        let call = ToolCall::parse(
            format!("call{seq}"),
            "render_explainer".into(),
            &json!({"spec":spec}).to_string(),
        )
        .unwrap();
        let run = db::request_tool_run(&database, &reply.id, &call, seq, None).unwrap();
        let context = ToolContext {
            conversation_id: chat.id.clone(),
            message_id: reply.id.clone(),
            run_id: Some(run.clone()),
            permitted_attachment_ids: vec![],
            cancel: rx.clone(),
        };
        let result = registry.execute(&call, &context).await.unwrap();
        assert_eq!(result.is_error, seq == 3, "{:?}", result.output);
        if seq == 0 {
            first = Some(result.output["surfaceId"].as_str().unwrap().to_owned());
            assert_eq!(
                registry.execute(&call, &context).await.unwrap().output,
                result.output
            );
            let mut other = call.clone();
            other.arguments["spec"]["title"] = json!("Different");
            assert!(registry.execute(&other, &context).await.unwrap().is_error);
        }
        db::update_tool_run(
            &database,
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
    let history = db::list_messages(&database, &chat.id).unwrap();
    assert_eq!(history[0].surfaces.len(), 3);
    assert_eq!(
        serde_json::to_value(&history[0].surfaces[0]).unwrap()["payload"],
        fixture("sequence")
    );
    let branch = db::branch_conversation(&database, &chat.id, &reply.id).unwrap();
    let copied = db::list_messages(&database, &branch.id).unwrap();
    assert_eq!(copied[0].surfaces.len(), 3);
    for (old, new) in history[0].surfaces.iter().zip(&copied[0].surfaces) {
        assert_ne!(old.id, new.id);
        assert_eq!(old.sequence, new.sequence);
        assert_eq!(
            serde_json::to_value(old).unwrap()["payload"],
            serde_json::to_value(new).unwrap()["payload"]
        );
    }
    db::with_db(&database,|c| {
        let mismatched:i64=c.query_row("SELECT count(*) FROM message_surfaces s JOIN message_tool_runs r ON r.id=s.tool_run_id WHERE r.message_id!=s.message_id",[],|r|r.get(0))?;assert_eq!(mismatched,0);
        c.execute("UPDATE message_surfaces SET payload_json='{}' WHERE id=?1",[first.unwrap()])?; Ok(())
    }).unwrap();
    let invalid = db::list_messages(&database, &chat.id).unwrap();
    assert_eq!(
        serde_json::to_value(&invalid[0].surfaces[0]).unwrap()["invalid"],
        true
    );
    assert!(crate::providers::surface_context(&copied[0])
        .unwrap()
        .contains("arr[2]"));
    db::delete_conversation(&database, &chat.id).unwrap();
    assert_eq!(
        db::list_messages(&database, &branch.id).unwrap()[0]
            .surfaces
            .len(),
        3
    );
    db::delete_conversation(&database, &branch.id).unwrap();
    db::with_db(&database, |c| {
        for table in [
            "message_surfaces",
            "message_tool_runs",
            "pragma_foreign_key_check",
        ] {
            assert_eq!(
                c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))?,
                0
            );
        }
        Ok(())
    })
    .unwrap();
    drop(registry);
    drop(database);
    std::fs::remove_dir_all(root).unwrap();
}
fn rows(c: &Connection, sql: &str) -> Vec<Vec<rusqlite::types::Value>> {
    let mut stmt = c.prepare(sql).unwrap();
    let columns = stmt.column_count();
    stmt.query_map([], |r| (0..columns).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}
#[test]
fn frozen_schema_11_preserves_every_surface_byte_and_constraint_and_reopens_idempotently() {
    let root = std::env::temp_dir().join(format!("personal-chat-v11-{}", db::new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("test.sqlite3");
    let old = Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../../tests/fixtures/schema-v11.sql"))
        .unwrap();
    old.execute_batch("PRAGMA foreign_keys=ON; INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Historical','openai','fixture','t','t'); INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES ('m','c','assistant','Exact original text','complete','t');").unwrap();
    for (seq, kind, payload) in [
        (
            0,
            "chart",
            r#"{ "type":"bar", "title":"Café", "series":[{"label":"N","valueFormat":"raw"}], "data":[{"x":"A","values":[1]}] }"#,
        ),
        (
            1,
            "diagram",
            r#"{"type":"flow","title":"Old graph","nodes":[{"id":"a","label":"A"}],"edges":[]}"#,
        ),
        (
            2,
            "learning_activity",
            r#"{"kind":"question","title":"Recall","prompt":"Why?","answerType":"short_text","hints":[]}"#,
        ),
    ] {
        old.execute("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,status,sequence,started_at) VALUES (?1,'m',?1,?2,'{}','complete',?3,'exact timestamp')",params![format!("run{seq}"),if kind=="learning_activity"{"present_learning_activity".into()}else{format!("render_{kind}")},seq]).unwrap();
        old.execute(
            "INSERT INTO message_surfaces VALUES (?1,'m',?2,?3,?4,?5,'original timestamp')",
            params![format!("s{seq}"), kind, payload, seq, format!("run{seq}")],
        )
        .unwrap();
    }
    let original = rows(&old, "SELECT * FROM message_surfaces ORDER BY sequence");
    let runs = rows(&old, "SELECT * FROM message_tool_runs ORDER BY sequence");
    drop(old);
    for _ in 0..2 {
        let database = db::open(&path).unwrap();
        db::with_db(&database, |c| {
            assert_eq!(
                rows(c, "SELECT * FROM message_surfaces ORDER BY sequence"),
                original
            );
            assert_eq!(
                rows(c, "SELECT * FROM message_tool_runs ORDER BY sequence"),
                runs
            );
            for (sql, n) in [
                ("PRAGMA user_version", 13),
                ("PRAGMA foreign_keys", 1),
                ("SELECT count(*) FROM pragma_foreign_key_check", 0),
            ] {
                assert_eq!(c.query_row(sql, [], |r| r.get::<_, i64>(0))?, n);
            }
            // Exercise CHECK, FK, both UNIQUE constraints, byte size and sequence bounds.
            for (kind, payload, seq, run, message) in [
                ("unknown", "{}", 3, None, "m"),
                ("chart", "{}", 8, None, "m"),
                ("chart", "{}", -1, None, "m"),
                ("chart", "{}", 0, None, "m"),
                ("chart", "{}", 3, Some("run0"), "m"),
                ("chart", "{}", 3, Some("missing"), "m"),
                ("chart", "{}", 3, None, "missing"),
            ] {
                assert!(c
                    .execute(
                        "INSERT INTO message_surfaces VALUES ('bad',?1,?2,?3,?4,?5,'t')",
                        params![message, kind, payload, seq, run]
                    )
                    .is_err());
            }
            assert!(c
                .execute(
                    "INSERT INTO message_surfaces VALUES ('huge','m','chart',?1,3,NULL,'t')",
                    ["é".repeat(131073)]
                )
                .is_err());
            // All four kinds, including the new one, are admitted by the migrated CHECK.
            c.execute(
                "INSERT INTO message_surfaces VALUES ('new','m','explainer','{}',3,NULL,'t')",
                [],
            )?;
            c.execute("DELETE FROM message_surfaces WHERE id='new'", [])?;
            Ok(())
        })
        .unwrap();
        assert_eq!(
            db::list_messages(&database, "c").unwrap()[0].surfaces.len(),
            3
        );
    }
    let database = db::open(&path).unwrap();
    let branch = db::branch_conversation(&database, "c", "m").unwrap();
    let copies = db::list_messages(&database, &branch.id).unwrap();
    assert_eq!(copies[0].surfaces.len(), 3);
    db::with_db(&database,|c| {
        let copy_rows=rows(c,&format!("SELECT kind,payload_json,sequence,created_at FROM message_surfaces WHERE message_id='{}' ORDER BY sequence",copies[0].id));
        assert_eq!(copy_rows,original.iter().map(|r|vec![r[2].clone(),r[3].clone(),r[4].clone(),r[6].clone()]).collect::<Vec<_>>());
        c.execute("DELETE FROM message_tool_runs WHERE id='run0'",[])?;
        assert!(c.query_row("SELECT tool_run_id FROM message_surfaces WHERE id='s0'",[],|r|r.get::<_,Option<String>>(0))?.is_none());Ok(())
    }).unwrap();
    db::delete_conversation(&database, "c").unwrap();
    assert_eq!(
        db::list_messages(&database, &branch.id).unwrap()[0]
            .surfaces
            .len(),
        3
    );
    db::delete_conversation(&database, &branch.id).unwrap();
    db::with_db(&database, |c| {
        assert!(rows(c, "SELECT * FROM message_surfaces").is_empty());
        assert!(rows(c, "PRAGMA foreign_key_check").is_empty());
        Ok(())
    })
    .unwrap();
    drop(database);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn explainer_hydration_keeps_nine_queries_for_small_and_large_histories() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SELECTS: AtomicUsize = AtomicUsize::new(0);
    fn trace(event: rusqlite::trace::TraceEvent<'_>) {
        if matches!(event, rusqlite::trace::TraceEvent::Stmt(_,sql) if sql.trim_start().starts_with("SELECT"))
        {
            SELECTS.fetch_add(1, Ordering::SeqCst);
        }
    }
    for size in [20, 200] {
        let root = std::env::temp_dir().join(format!("personal-chat-c1-hydrate-{}", db::new_id()));
        let database = db::open(&root.join("test.sqlite3")).unwrap();
        let chat = db::create_conversation(&database, None, Some(("openai", "fixture"))).unwrap();
        db::with_db(&database,|c| {
            for i in 0..size {
                let id=format!("m{i}");
                c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES (?1,?2,'assistant','Visual','complete','t')",params![id,chat.id])?;
                c.execute("INSERT INTO message_surfaces VALUES (?1,?2,'explainer',?3,0,NULL,'t')",params![format!("s{i}"),id,fixture("sequence").to_string()])?;
            } Ok(())
        }).unwrap();
        database.lock().unwrap().trace_v2(
            rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
            Some(trace),
        );
        SELECTS.store(0, Ordering::SeqCst);
        let page = db::message_page(
            &database,
            &chat.id,
            db::MessagePageInput {
                limit: Some(120),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
        assert_eq!(page.messages.len(), size.min(120));
        assert!(page.messages.iter().all(|m| m.surfaces.len() == 1
            && serde_json::to_value(&m.surfaces[0]).unwrap()["payload"]["type"] == "sequence"));
        drop(database);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn failed_explainer_migration_rolls_back_table_rows_and_version() {
    let root = std::env::temp_dir().join(format!("personal-chat-c1-rollback-{}", db::new_id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("test.sqlite3");
    let old = Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../../tests/fixtures/schema-v11.sql"))
        .unwrap();
    // Historical corruption is rejected without replacing the source relation.
    old.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
    old.execute(
        "INSERT INTO message_surfaces VALUES ('bad','missing','chart','{}',0,NULL,'exact')",
        [],
    )
    .unwrap();
    let original = rows(&old, "SELECT * FROM message_surfaces");
    drop(old);
    assert!(db::open(&path).is_err());
    let old = Connection::open(&path).unwrap();
    assert_eq!(rows(&old, "SELECT * FROM message_surfaces"), original);
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        11
    );
    assert_eq!(
        old.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='message_surfaces_next'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    drop(old);
    std::fs::remove_dir_all(root).unwrap();
}
