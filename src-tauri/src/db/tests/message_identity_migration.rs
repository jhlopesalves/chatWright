//! Frozen production-schema fixtures only: never resolve a Tauri data directory.
use super::migrate_message_identity;
use crate::db::{self, new_id, MessagePageInput};
use rusqlite::{params, types::Value, Connection};

fn rows(connection: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut statement = connection.prepare(sql).unwrap();
    let count = statement.column_count();
    statement
        .query_map([], |r| (0..count).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn fixture(connection: &Connection) {
    connection
        .execute_batch(include_str!("../../../../tests/fixtures/schema-v12.sql"))
        .unwrap();
    connection.execute_batch(r#"PRAGMA foreign_keys=ON;
        INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at)
        VALUES ('c','Historical baseline','openai','fixture','2026-11-01','2026-11-02');
        INSERT INTO messages(id,conversation_id,role,content,status,created_at)
        VALUES ('z','c','user','First with tied timestamp','complete','2026-11-01T00:00:00Z'),
               ('a','c','assistant','Second with tied timestamp','complete','2026-11-01T00:00:00Z');
        UPDATE messages SET provider_id='openai',model_id='fixture',prompt_tokens=12,
          completion_tokens=8,reported_cost_usd=0.125,cost_usd=0.125,cost_source='provider-reported',
          request_id='original request',provider_state='[]' WHERE id='a';
        INSERT INTO attachments VALUES ('file','original.txt','text/plain','text','synthetic-file',5,'original hash','t',0);
        INSERT INTO message_attachments VALUES ('z','file',0);
        INSERT INTO attachment_extractions VALUES ('file','plain',1,'Exact extracted text','{ "bytes": 5 }','t');
        INSERT INTO message_tool_runs VALUES ('run','a','call','render_chart','{ "exact": true }','{ "saved": true }','complete',0,'original request','start','finish',NULL);
        INSERT INTO message_surfaces VALUES ('surface','a','chart','{ "type":"bar", "title":"Café", "series":[{"label":"N","valueFormat":"raw"}], "data":[{"x":"A","values":[1]}] }',0,'run','t');
        INSERT INTO message_request_modes VALUES ('z','study',1),('z','visual',0);
        INSERT INTO message_web(message_id,enabled,used,search_calls,reported_cost_usd,cost_source,included_in_reported_total,unknown_cost)
          VALUES ('a',1,1,1,0.025,'provider-reported',1,0);
        INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at,branched_from_conversation_id,branched_from_message_id)
          VALUES ('branch','Branch','openai','fixture','t','t','c','a');
        INSERT INTO messages(id,conversation_id,role,content,status,created_at,history_copy)
          VALUES ('copy','branch','assistant','Copied reply','complete','t',1),
                 ('ambiguous','c','assistant','Previously imported or copied','complete','2026-11-02',1);"#).unwrap();
    // More than a page, with insertion order deliberately different from IDs.
    for index in 0..155 {
        connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES (?1,'c','user',?1,'complete','2026-11-03T01:00:00-03:00')",[format!("message-{}",155-index)]).unwrap();
    }
}

#[test]
fn schema_12_preserves_every_old_column_relation_order_accounting_and_page_on_reopen() {
    let directory = std::env::temp_dir().join(format!("chatwright-schema12-{}", new_id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("synthetic.sqlite3");
    let old = Connection::open(&path).unwrap();
    fixture(&old);
    let columns = old
        .prepare("SELECT name FROM pragma_table_info('messages') ORDER BY cid")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join(",");
    let old_messages = rows(&old, &format!("SELECT {columns} FROM messages ORDER BY id"));
    let order = rows(
        &old,
        "SELECT id FROM messages WHERE conversation_id='c' ORDER BY created_at,rowid",
    );
    let tables = old
        .prepare(
            "SELECT name FROM sqlite_schema WHERE type='table' AND name!='messages' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let snapshots: Vec<_> = tables
        .iter()
        .map(|table| {
            (
                table.clone(),
                rows(&old, &format!("SELECT * FROM {table} ORDER BY 1")),
            )
        })
        .collect();
    drop(old);
    for reopen in 0..2 {
        let database = db::open(&path).unwrap();
        {
            let connection = database.lock().unwrap();
            assert_eq!(
                rows(
                    &connection,
                    &format!("SELECT {columns} FROM messages ORDER BY id")
                ),
                old_messages
            );
            for (table, expected) in &snapshots {
                assert_eq!(
                    &rows(&connection, &format!("SELECT * FROM {table} ORDER BY 1")),
                    expected,
                    "{table}"
                );
            }
            assert_eq!(
                rows(
                    &connection,
                    "SELECT id FROM messages WHERE conversation_id='c' ORDER BY position"
                ),
                order
            );
            assert_eq!(
                rows(&connection, "PRAGMA integrity_check"),
                vec![vec![Value::Text("ok".into())]]
            );
            assert!(rows(&connection, "PRAGMA foreign_key_check").is_empty());
            assert_eq!(
                connection
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                13
            );
            assert_eq!(
                connection
                    .query_row("SELECT count(*) FROM messages WHERE position<0", [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap(),
                0
            );
            assert_eq!(connection.query_row("SELECT count(*) FROM messages m WHERE (position=0 AND predecessor_id IS NOT NULL) OR (position>0 AND NOT EXISTS(SELECT 1 FROM messages p WHERE p.id=m.predecessor_id AND p.conversation_id=m.conversation_id AND p.position=m.position-1))",[],|r|r.get::<_,i64>(0)).unwrap(),0);
            assert_eq!(
                connection
                    .query_row("SELECT provenance FROM messages WHERE id='copy'", [], |r| r
                        .get::<_, String>(0))
                    .unwrap(),
                "branch_copy"
            );
            assert_eq!(
                connection
                    .query_row(
                        "SELECT provenance FROM messages WHERE id='ambiguous'",
                        [],
                        |r| r.get::<_, String>(0)
                    )
                    .unwrap(),
                "legacy_unknown"
            );
            assert!(!connection
                .query_row(
                    "SELECT usage_local FROM messages WHERE id='ambiguous'",
                    [],
                    |r| r.get::<_, bool>(0)
                )
                .unwrap());
            if reopen == 1 {
                assert_eq!(connection.total_changes(), 0);
            }
            connection.execute("INSERT INTO conversation_fts(conversation_fts,rank) VALUES ('integrity-check',1)",[]).unwrap();
        }
        let mut page = db::message_page(
            &database,
            "c",
            MessagePageInput {
                limit: Some(37),
                ..Default::default()
            },
        )
        .unwrap();
        let mut actual = page
            .messages
            .iter()
            .map(|m| m.id.clone())
            .collect::<Vec<_>>();
        while page.has_more_before {
            page = db::message_page(
                &database,
                "c",
                MessagePageInput {
                    before: page.before_cursor,
                    limit: Some(37),
                    ..Default::default()
                },
            )
            .unwrap();
            let mut previous = page
                .messages
                .iter()
                .map(|m| m.id.clone())
                .collect::<Vec<_>>();
            previous.extend(actual);
            actual = previous;
        }
        assert_eq!(
            actual,
            order
                .iter()
                .map(|r| match &r[0] {
                    Value::Text(id) => id.clone(),
                    _ => panic!("expected identity"),
                })
                .collect::<Vec<_>>()
        );
        let usage = db::usage(&database, "conversation", Some("c"), None, None).unwrap();
        assert_eq!(
            (usage.prompt_tokens, usage.completion_tokens, usage.cost_usd),
            (12, 8, 0.125)
        );
        assert_eq!(usage.unknown_cost_count, 0);
        assert!(db::list_messages(&database, "c")
            .unwrap()
            .iter()
            .all(|m| m.provenance == "legacy_unknown"));
        assert!(
            !db::search_conversations(&database, "Historical", false, 20, 0)
                .unwrap()
                .is_empty()
        );
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn failed_backfill_rolls_back_schema_version_metadata_and_preserves_retry() {
    let mut connection = Connection::open_in_memory().unwrap();
    fixture(&connection);
    let messages = rows(&connection, "SELECT * FROM messages ORDER BY id");
    connection.execute_batch("CREATE TRIGGER fail_backfill BEFORE UPDATE ON messages WHEN NEW.id='a' BEGIN SELECT RAISE(ABORT,'synthetic migration failure'); END").unwrap();
    assert!(migrate_message_identity(&mut connection).is_err());
    assert_eq!(
        connection
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        12
    );
    assert_eq!(
        rows(&connection, "SELECT * FROM messages ORDER BY id"),
        messages
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT count(*) FROM pragma_table_info('messages') WHERE name='position'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT count(*) FROM sqlite_temp_schema WHERE name='message_order_migration'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    connection
        .execute_batch("DROP TRIGGER fail_backfill")
        .unwrap();
    migrate_message_identity(&mut connection).unwrap();
    assert!(rows(&connection, "PRAGMA foreign_key_check").is_empty());
}

#[test]
fn stored_order_constraints_reject_gaps_reparenting_and_metadata_rewrites() {
    let database = db::test_support::memory_database();
    let chat = db::test_support::fixture_chat(&database);
    let first = db::list_messages(&database, &chat.id).unwrap().remove(0);
    let connection = database.lock().unwrap();
    for (column, value) in [
        ("position", "10"),
        ("predecessor_id", "'missing'"),
        ("conversation_id", "'missing'"),
        ("provenance", "'imported'"),
        ("usage_local", "0"),
        ("history_copy", "1"),
    ] {
        assert!(connection
            .execute(
                &format!("UPDATE messages SET {column}={value} WHERE id=?1"),
                [&first.id]
            )
            .is_err());
    }
    assert!(connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,position,predecessor_id) VALUES ('bad',?1,'user','bad','complete','t',2,?2)",params![chat.id,first.id]).is_err());
    assert!(connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,position,predecessor_id) VALUES ('bad',?1,'user','bad','complete','t',1,NULL)",[&chat.id]).is_err());
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn deleted_schema_12_source_leaves_honest_unknown_origin_and_unchanged_usage_on_restart() {
    let directory = std::env::temp_dir().join(format!("chatwright-orphan-{}", new_id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("synthetic.sqlite3");
    let old = Connection::open(&path).unwrap();
    fixture(&old);
    old.execute_batch("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at,branched_from_conversation_id,branched_from_message_id)
        VALUES ('orphan','Orphan','openai','fixture','t','t','c','a');
        INSERT INTO messages(id,conversation_id,role,content,status,created_at,history_copy,prompt_tokens,completion_tokens,cost_usd)
        VALUES ('orphan-z','orphan','user','First retained copy','complete','2026-11-01',1,NULL,NULL,NULL),
               ('orphan-a','orphan','assistant','Second retained copy','complete','2026-11-01',1,12,8,0.125);
        DELETE FROM conversations WHERE id='c';").unwrap();
    // Both foreign keys really were nullified by deletion before upgrading.
    assert_eq!(rows(&old, "SELECT branched_from_conversation_id,branched_from_message_id FROM conversations WHERE id='orphan'"), vec![vec![Value::Null, Value::Null]]);
    let before = rows(&old, "SELECT * FROM messages ORDER BY id");
    let columns = old
        .prepare("SELECT name FROM pragma_table_info('messages') ORDER BY cid")
        .unwrap()
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join(",");
    drop(old);
    for _ in 0..2 {
        let database = db::open(&path).unwrap();
        let messages = db::list_messages(&database, "orphan").unwrap();
        assert_eq!(
            messages
                .iter()
                .map(|m| (m.id.as_str(), m.position, m.predecessor_id.as_deref()))
                .collect::<Vec<_>>(),
            vec![("orphan-z", 0, None), ("orphan-a", 1, Some("orphan-z"))]
        );
        assert!(messages
            .iter()
            .all(|m| m.history_copy && !m.usage_local && m.provenance == "legacy_unknown"));
        let chat = db::get_conversation(&database, "orphan").unwrap();
        assert!(
            chat.branched_from_conversation_id.is_none() && chat.branched_from_message_id.is_none()
        );
        let usage = db::usage(&database, "conversation", Some("orphan"), None, None).unwrap();
        assert_eq!(
            (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cost_usd,
                usage.unknown_cost_count
            ),
            (0, 0, 0.0, 0)
        );
        let connection = database.lock().unwrap();
        assert_eq!(
            rows(
                &connection,
                &format!("SELECT {columns} FROM messages ORDER BY id")
            ),
            before
        );
        assert!(rows(&connection, "PRAGMA foreign_key_check").is_empty());
    }
    std::fs::remove_dir_all(directory).unwrap();
}
