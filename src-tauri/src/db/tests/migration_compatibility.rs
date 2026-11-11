use crate::db::{self, new_id};
use rusqlite::{params, Connection};

fn rows(c: &Connection, sql: &str) -> Vec<Vec<rusqlite::types::Value>> {
    let mut statement = c.prepare(sql).unwrap();
    let n = statement.column_count();
    statement
        .query_map([], |r| (0..n).map(|i| r.get(i)).collect())
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn frozen_historical_schemas_preserve_relations_provenance_and_verbatim_payloads() {
    for (version, schema) in [
        (
            8,
            include_str!("../../../../tests/fixtures/schema-v8-historical.sql"),
        ),
        (
            10,
            include_str!("../../../../tests/fixtures/schema-v10.sql"),
        ),
        (
            11,
            include_str!("../../../../tests/fixtures/schema-v11.sql"),
        ),
        (
            12,
            include_str!("../../../../tests/fixtures/schema-v12.sql"),
        ),
    ] {
        let root = std::env::temp_dir().join(format!(
            "personal-chat-migration-compatibility-{}",
            new_id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("fixture.sqlite3");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(schema).unwrap();
        old.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES ('c','Historical','openai','fixture','t','t');
            INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,provider_state) VALUES ('u','c','user','Exact prior question','complete','t',NULL,NULL,NULL),('a','c','assistant','Exact prior answer','complete','t','openai','fixture','[]');
            INSERT INTO attachments VALUES ('file','original.txt','text/plain','text','file',5,'original hash','t',0);
            INSERT INTO message_attachments VALUES ('u','file',0);").unwrap();
        if version == 8 {
            assert_eq!(
                old.query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE name='attachment_search_update'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
        }
        if version >= 10 {
            old.execute_batch("INSERT INTO message_tool_runs(id,message_id,call_id,tool_name,arguments_json,result_json,status,sequence,provider_request_id,started_at,finished_at) VALUES ('run','a','call','render_chart','{ \"exact\": true }','{ \"saved\": true }','complete',0,'original request','start','finish');").unwrap();
        }
        let payload = "{ \"type\":\"bar\", \"title\":\"Café\", \"series\":[{\"label\":\"N\",\"valueFormat\":\"raw\"}], \"data\":[{\"x\":\"A\",\"values\":[1]}] }";
        if version >= 11 {
            old.execute("INSERT INTO message_surfaces VALUES ('surface','a','chart',?1,0,'run','original timestamp')",[payload]).unwrap();
            old.execute_batch(
                "INSERT INTO message_request_modes VALUES ('u','study',1),('u','visual',0);",
            )
            .unwrap();
        }
        let attachments = rows(&old, "SELECT * FROM attachments");
        let links = rows(&old, "SELECT * FROM message_attachments");
        let tools = if version >= 10 {
            rows(&old, "SELECT * FROM message_tool_runs")
        } else {
            vec![]
        };
        let surfaces = if version >= 11 {
            rows(&old, "SELECT * FROM message_surfaces")
        } else {
            vec![]
        };
        drop(old);
        for reopen in 0..2 {
            let database = db::open(&path).unwrap();
            db::with_db(&database,|c| {
                for (sql, expected) in [("PRAGMA user_version",13),("PRAGMA foreign_keys",1),("SELECT count(*) FROM pragma_foreign_key_check",0)] {
                    assert_eq!(c.query_row(sql,[],|r|r.get::<_,i64>(0))?,expected,"schema {version}: {sql}");
                }
                for name in ["message_search_insert", "message_search_update", "search_insert", "search_update", "search_delete", "attachment_search_insert", "attachment_search_update", "attachment_search_rename", "attachment_references", "messages_conversation", "messages_usage", "conversations_order", "search_document_message", "search_document_conversation"] {
                    assert_eq!(c.query_row("SELECT count(*) FROM sqlite_schema WHERE name=?1 AND type IN ('index','trigger')",[name],|r|r.get::<_,i64>(0))?,1,"schema {version}: missing {name}");
                }
                assert_eq!(rows(c,"SELECT * FROM attachments"), attachments);
                assert_eq!(rows(c,"SELECT * FROM message_attachments"), links);
                assert_eq!(rows(c,"SELECT * FROM message_tool_runs"), tools);
                let preserved=rows(c,"SELECT * FROM message_surfaces WHERE kind!='explainer'");
                assert_eq!(preserved, surfaces);
                if version >= 11 {
                    assert_eq!(c.query_row("SELECT payload_json FROM message_surfaces WHERE id='surface'",[],|r|r.get::<_,String>(0))?,payload);
                    assert_eq!(c.query_row("SELECT count(*) FROM message_request_modes WHERE message_id='u'",[],|r|r.get::<_,i64>(0))?,2);
                }
                if reopen == 0 {
                    c.execute("INSERT INTO message_surfaces VALUES ('explainer','a','explainer',?1,1,NULL,'t')",params![include_str!("../../../../tests/fixtures/rust-array-explainer.json")])?;
                }
                assert_eq!(c.query_row("SELECT count(*) FROM message_surfaces WHERE kind='explainer'",[],|r|r.get::<_,i64>(0))?,1);
                c.execute("INSERT INTO conversation_fts(conversation_fts,rank) VALUES ('integrity-check',1)",[])?;
                Ok(())
            }).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
