use super::{message_row, message_web, save_message_web, MESSAGE_COLUMNS};
use crate::db::test_support::{finish_web, fixture_chat, memory_database, web_fixture};
use crate::db::{
    branch_conversation, create_conversation, delete_conversation, generation_result,
    get_conversation, insert_message, list_messages, message_page, new_id, open,
    update_conversation, usage, with_db, MessagePageInput,
};
use rusqlite::params;
use serde_json::json;

#[test]
fn batched_hydration_matches_legacy_and_has_constant_select_count() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SELECTS: AtomicUsize = AtomicUsize::new(0);
    fn count(event: rusqlite::trace::TraceEvent<'_>) {
        if matches!(event, rusqlite::trace::TraceEvent::Stmt(_, sql) if sql.trim_start().starts_with("SELECT"))
        {
            SELECTS.fetch_add(1, Ordering::SeqCst);
        }
    }
    for size in [20, 200, 1000] {
        let database = memory_database();
        let chat = fixture_chat(&database);
        with_db(&database, |c| {
                c.execute("DELETE FROM messages WHERE conversation_id=?1",[&chat.id])?;
                for id in ["first","second"] { c.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at,staged) VALUES (?1,?1,'text/plain','text',?1,4,'hash','2026-10-07',0)",[id])?; }
                for index in 0..size {
                    let id=format!("m-{index}");
                    c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,history_copy,provider_state,provenance,usage_local) VALUES (?1,?2,?3,?4,'complete','2026-10-07T12:00:00Z',?5,'[]',CASE WHEN ?5 THEN 'branch_copy' ELSE 'local' END,1-?5)",params![id,chat.id,if index%2==0 {"user"} else {"assistant"},format!("Turn {index}: ```python\nprint('fixture')\n```"),index%5==0])?;
                    // Insert backwards to distinguish relation order from insertion order.
                    c.execute("INSERT INTO message_attachments VALUES (?1,'second',1), (?1,'first',0)",[&id])?;
                    if index%2==1 { save_message_web(c,&id,&web_fixture("openrouter"))?; }
                }
                Ok(())
            }).unwrap();
        database.lock().unwrap().trace_v2(
            rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
            Some(count),
        );
        SELECTS.store(0, Ordering::SeqCst);
        let start = std::time::Instant::now();
        let batched = list_messages(&database, &chat.id).unwrap();
        let batch_time = start.elapsed();
        assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
        SELECTS.store(0, Ordering::SeqCst);
        let start = std::time::Instant::now();
        let legacy=with_db(&database, |c| {
                let mut stmt=c.prepare(&format!("SELECT {MESSAGE_COLUMNS} FROM messages WHERE conversation_id=?1 ORDER BY created_at,rowid"))?;
                let mut rows=stmt.query_map([&chat.id],message_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
                for row in &mut rows { row.attachments=crate::attachments::message_attachments(c,&row.id)?;row.web=message_web(c,&row.id)?; }
                Ok(rows)
            }).unwrap();
        let legacy_time = start.elapsed();
        let old_count = SELECTS.load(Ordering::SeqCst);
        assert_eq!(old_count, 1 + 2 * size + 3 * (size / 2));
        assert_eq!(
            serde_json::to_value(&batched).unwrap(),
            serde_json::to_value(&legacy).unwrap()
        );
        assert_eq!(batched[0].attachments[0].id, "first");
        assert_eq!(batched.last().unwrap().id, format!("m-{}", size - 1));
        assert_eq!(batched[1].web.as_ref().unwrap().citations[0].position, 0);
        assert_eq!(batched[1].provider_state, legacy[1].provider_state);
        with_db(&database,|c| {
            c.execute(r#"INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,result_json,status,sequence,started_at) VALUES ('fixture-tool',?1,'call','test_echo','{"text":"exact"}','{"echo":"exact"}','complete',0,'2026-11-01')"#,[format!("m-{}",size-1)])?;Ok(())
        }).unwrap();
        SELECTS.store(0, Ordering::SeqCst);
        let with_tools = message_page(&database, &chat.id, MessagePageInput::default()).unwrap();
        assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
        assert_eq!(
            with_tools.messages.last().unwrap().tool_runs[0].result,
            Some(json!({"echo":"exact"}))
        );
        with_db(&database, |c| {
            c.execute("DELETE FROM message_tool_runs", [])?;
            Ok(())
        })
        .unwrap();

        eprintln!("hydration {size} messages: {old_count} -> 9 SELECTs; legacy {legacy_time:?}; batched {batch_time:?}");
        database
            .lock()
            .unwrap()
            .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
        let result = generation_result(&database, &chat.id, &batched[1].id).unwrap();
        assert_eq!(
            serde_json::to_value(result.message).unwrap(),
            serde_json::to_value(&batched[1]).unwrap()
        );
        assert!(generation_result(&database, "other", &batched[1].id).is_err());
        database.lock().unwrap().trace_v2(
            rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
            Some(count),
        );
        SELECTS.store(0, Ordering::SeqCst);
        let start = std::time::Instant::now();
        let mut page = message_page(&database, &chat.id, MessagePageInput::default()).unwrap();
        let page_time = start.elapsed();
        assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
        assert_eq!(page.messages.len(), size.min(120));
        assert!(!page.has_more_after);
        assert_eq!(page.has_more_before, size > 120);
        assert_eq!(page.history_input.len(), 1);
        let mut restored = page.messages.clone();
        while page.has_more_before {
            SELECTS.store(0, Ordering::SeqCst);
            page = message_page(
                &database,
                &chat.id,
                MessagePageInput {
                    before: page.before_cursor,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
            assert!(page.has_more_after);
            let mut previous = page.messages.clone();
            previous.extend(restored);
            restored = previous;
        }
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            serde_json::to_value(&batched).unwrap()
        );
        assert_eq!(
            restored
                .iter()
                .map(|m| &m.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            size
        );
        eprintln!(
            "latest page {size} messages: {} mounted; 9 SELECTs; {page_time:?}",
            size.min(120)
        );
        if size == 1000 {
            SELECTS.store(0, Ordering::SeqCst);
            let start = std::time::Instant::now();
            let target = message_page(
                &database,
                &chat.id,
                MessagePageInput {
                    around: Some("m-700".into()),
                    ..Default::default()
                },
            )
            .unwrap();
            eprintln!(
                "target m-700: {:?}; {} messages",
                start.elapsed(),
                target.messages.len()
            );
            assert_eq!(SELECTS.load(Ordering::SeqCst), 9);
            assert_eq!(target.messages.len(), 120);
            assert_eq!(target.messages[59].id, "m-700");
            assert_eq!(target.messages[0].id, "m-641");
            assert_eq!(target.messages.last().unwrap().id, "m-760");
            assert!(target.has_more_before && target.has_more_after);
            let newer = message_page(
                &database,
                &chat.id,
                MessagePageInput {
                    after: target.after_cursor,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(newer.messages[0].id, "m-761");
            assert_eq!(newer.messages.last().unwrap().id, "m-880");
            database
                .lock()
                .unwrap()
                .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
            let branch = branch_conversation(&database, &chat.id, "m-700").unwrap();
            let copied = list_messages(&database, &branch.id).unwrap();
            assert_eq!(copied.len(), 701);
            let copied_page =
                message_page(&database, &branch.id, MessagePageInput::default()).unwrap();
            assert_eq!(copied_page.messages.len(), 120);
            assert!(copied_page
                .messages
                .iter()
                .all(|m| m.history_copy && m.attachments.len() == 2));
            assert_eq!(
                copied_page.messages.last().unwrap().content,
                batched[700].content
            );
            assert!(copied_page
                .messages
                .iter()
                .any(|m| m.web.as_ref().is_some_and(|w| !w.citations.is_empty())));
        }
        database
            .lock()
            .unwrap()
            .trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
    }
}

#[test]
fn message_page_bounds_and_cursor_scope_are_validated() {
    let database = memory_database();
    let chat = fixture_chat(&database);
    let other = fixture_chat(&database);
    assert!(message_page(
        &database,
        &chat.id,
        MessagePageInput {
            before: Some("a".into()),
            after: Some("b".into()),
            ..Default::default()
        }
    )
    .is_err());
    let target = list_messages(&database, &other.id).unwrap()[0].id.clone();
    assert!(message_page(
        &database,
        &chat.id,
        MessagePageInput {
            around: Some(target),
            ..Default::default()
        }
    )
    .is_err());
    assert_eq!(
        message_page(
            &database,
            &chat.id,
            MessagePageInput {
                limit: Some(0),
                ..Default::default()
            }
        )
        .unwrap()
        .messages
        .len(),
        1
    );
    assert!(
        message_page(&database, "missing", MessagePageInput::default())
            .unwrap()
            .messages
            .is_empty()
    );
}

#[test]
fn web_metadata_round_trips_and_branch_remains_independent_and_nonbillable() {
    let path = std::env::temp_dir().join(format!("personal-chat-web-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
    update_conversation(
        &database,
        &chat.id,
        serde_json::from_value(json!({"webMode":"auto"})).unwrap(),
    )
    .unwrap();
    insert_message(
        &database,
        &chat.id,
        "user",
        "Current documentation?",
        "complete",
        None,
        None,
    )
    .unwrap();
    let answer = insert_message(
        &database,
        &chat.id,
        "assistant",
        "",
        "partial",
        Some("openai"),
        Some("model"),
    )
    .unwrap();
    let web = web_fixture("openai");
    finish_web(&database, &answer, "complete", &web, None, Some(0.016)).unwrap();
    let before = usage(
        &database,
        "month",
        None,
        Some("2000-01-01T00:00:00Z"),
        Some("2100-01-01T00:00:00Z"),
    )
    .unwrap();
    let branch = branch_conversation(&database, &chat.id, &answer.id).unwrap();
    assert_eq!(branch.web_mode, "auto");
    let after = usage(
        &database,
        "month",
        None,
        Some("2000-01-01T00:00:00Z"),
        Some("2100-01-01T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after).unwrap()
    );
    drop(database);
    let database = open(&path).unwrap();
    let originals = list_messages(&database, &chat.id).unwrap();
    assert_eq!(originals[1].web.as_ref(), Some(&web));
    let copied = list_messages(&database, &branch.id).unwrap();
    assert_ne!(originals[1].id, copied[1].id);
    assert!(copied[1].history_copy);
    assert!(copied[1].cost_source.is_none());
    let mut copied_web = web.clone();
    copied_web.cost = crate::web::WebCost::default();
    assert_eq!(copied[1].web.as_ref(), Some(&copied_web));
    let nested = branch_conversation(&database, &branch.id, &copied[1].id).unwrap();
    delete_conversation(&database, &chat.id).unwrap();
    assert!(get_conversation(&database, &branch.id)
        .unwrap()
        .branched_from_conversation_id
        .is_none());
    assert_eq!(
        list_messages(&database, &branch.id).unwrap()[1]
            .web
            .as_ref(),
        Some(&copied_web)
    );
    assert_eq!(
        list_messages(&database, &nested.id).unwrap()[1]
            .web
            .as_ref(),
        Some(&copied_web)
    );
    let copied_usage = usage(&database, "conversation", Some(&branch.id), None, None).unwrap();
    assert_eq!(copied_usage.cost_usd, 0.0);
    assert_eq!(copied_usage.web_search_count, 0);
    assert_eq!(copied_usage.unknown_web_cost_count, 0);
    let generated = insert_message(
        &database,
        &branch.id,
        "assistant",
        "",
        "partial",
        Some("openai"),
        Some("model"),
    )
    .unwrap();
    finish_web(&database, &generated, "complete", &web, None, Some(0.016)).unwrap();
    let current = usage(&database, "conversation", Some(&branch.id), None, None).unwrap();
    assert_eq!(current.cost_usd, 0.016);
    assert_eq!(current.web_search_count, 1);
    // Deleting a source cascades its associated inline spans, independently
    // in each message namespace; the branch-of-branch retains its own copy.
    with_db(&database, |c| {
        c.execute(
            "DELETE FROM message_web_sources WHERE message_id=?1 AND id='s1'",
            [&copied[1].id],
        )?;
        Ok(())
    })
    .unwrap();
    assert_eq!(
        list_messages(&database, &branch.id).unwrap()[1]
            .web
            .as_ref()
            .unwrap()
            .citations
            .len(),
        1
    );
    assert_eq!(
        list_messages(&database, &nested.id).unwrap()[1]
            .web
            .as_ref()
            .unwrap()
            .citations
            .len(),
        3
    );
    delete_conversation(&database, &branch.id).unwrap();
    delete_conversation(&database, &nested.id).unwrap();
    for table in [
        "message_web",
        "message_web_sources",
        "message_citations",
        "web_activity",
    ] {
        assert_eq!(
            with_db(&database, |c| c.query_row(
                &format!("SELECT count(*) FROM {table}"),
                [],
                |r| r.get::<_, i64>(0)
            ))
            .unwrap(),
            0
        );
    }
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
    std::fs::remove_file(path).unwrap();
}

#[test]
fn final_text_and_web_provenance_commit_atomically() {
    let path = std::env::temp_dir().join(format!("personal-chat-web-atomic-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
    let answer = insert_message(
        &database,
        &chat.id,
        "assistant",
        "Existing partial text",
        "partial",
        Some("openai"),
        Some("model"),
    )
    .unwrap();
    let mut web = web_fixture("openai");
    web.citations[0].source_id = "missing-source".into();
    assert!(finish_web(&database, &answer, "complete", &web, None, Some(0.016)).is_err());
    let unchanged = &list_messages(&database, &chat.id).unwrap()[0];
    assert_eq!(unchanged.content, "Existing partial text");
    assert_eq!(unchanged.status, "partial");
    assert!(unchanged.web.is_none());
    assert!(unchanged.estimated_cost_usd.is_none());
    let valid = web_fixture("openai");
    finish_web(&database, &answer, "complete", &valid, None, Some(0.016)).unwrap();
    // Replacing an existing result is also transactional; a broken update
    // cannot delete the previously saved sources or final answer.
    assert!(finish_web(&database, &answer, "failed", &web, None, Some(99.0)).is_err());
    let saved = &list_messages(&database, &chat.id).unwrap()[0];
    assert_eq!(saved.status, "complete");
    assert_eq!(saved.web.as_ref(), Some(&valid));
    assert_eq!(saved.estimated_cost_usd, Some(0.016));
    drop(database);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn generation_history_uses_four_queries_and_preserves_both_provider_request_bodies() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SELECTS: AtomicUsize = AtomicUsize::new(0);
    fn count(event: rusqlite::trace::TraceEvent<'_>) {
        if matches!(event, rusqlite::trace::TraceEvent::Stmt(_, sql) if sql.trim_start().starts_with("SELECT"))
        {
            SELECTS.fetch_add(1, Ordering::SeqCst);
        }
    }
    let database = memory_database();
    let chat = fixture_chat(&database);
    let reply = insert_message(
        &database,
        &chat.id,
        "assistant",
        "Exact answer",
        "complete",
        Some("openai"),
        Some("gpt-6.1-sol"),
    )
    .unwrap();
    finish_web(
        &database,
        &reply,
        "complete",
        &web_fixture("openai"),
        None,
        None,
    )
    .unwrap();
    with_db(&database, |c| {
        c.execute("UPDATE messages SET provider_state='[{\"type\":\"reasoning\",\"id\":\"r\",\"encrypted_content\":\"opaque\"}]',pricing_snapshot=?2 WHERE id=?1",params![reply.id, "large diagnostic".repeat(10000)])?;
        c.execute("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,result_json,status,sequence,started_at) VALUES ('run',?1,'call','render_chart','{}','{}','complete',0,'t')",[&reply.id])?;
        c.execute("INSERT INTO message_surfaces VALUES ('surface',?1,'chart',?2,0,'run','t')",params![reply.id,r#"{"type":"bar","title":"Exact data","series":[{"label":"N","valueFormat":"raw"}],"data":[{"x":"A","values":[1]}]}"#])?;
        c.execute("INSERT INTO message_request_modes VALUES (?1,'visual',0)",[&reply.id])?;
        Ok(())
    }).unwrap();
    let full = list_messages(&database, &chat.id).unwrap();
    database.lock().unwrap().trace_v2(
        rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
        Some(count),
    );
    SELECTS.store(0, Ordering::SeqCst);
    let lean = crate::db::generation_history(&database, &chat.id).unwrap();
    assert_eq!(SELECTS.load(Ordering::SeqCst), 4);
    assert!(lean[1].web.is_none());
    assert!(lean[1].tool_runs.is_empty());
    assert_eq!(lean[1].provider_state, full[1].provider_state);
    assert_eq!(lean[1].request_modes, full[1].request_modes);
    assert_eq!(
        serde_json::to_value(&lean[1].surfaces).unwrap(),
        serde_json::to_value(&full[1].surfaces).unwrap()
    );
    let mut direct = chat.clone();
    direct.provider_id = "openai".into();
    direct.model_id = "gpt-6.1-sol".into();
    assert_eq!(
        crate::providers::openai::build_request(&direct, None, "instructions", &full),
        crate::providers::openai::build_request(&direct, None, "instructions", &lean)
    );
    assert_eq!(
        crate::providers::openrouter::build_request(&chat, None, "instructions", &full, None),
        crate::providers::openrouter::build_request(&chat, None, "instructions", &lean, None)
    );
}
