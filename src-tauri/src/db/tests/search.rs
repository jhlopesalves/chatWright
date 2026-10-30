use crate::db::test_support::{fixture_chat, memory_database};
use crate::db::{
    branch_conversation, delete_conversation, insert_message, save_assistant, save_folder,
    search_conversations, with_db, AssistantInput,
};
use rusqlite::params;
use serde_json::json;

#[test]
fn technical_search_preserves_literal_punctuation_and_escapes_wildcards() {
    let database = memory_database();
    let chat = fixture_chat(&database);
    with_db(&database, |c| {
        // Probe the actual bundled tokenizer, rather than inferring support
        // from a system sqlite3 binary. Two-character C# still needs fallback.
        let trigram = c
            .execute_batch(
                "CREATE VIRTUAL TABLE temp.trigram_probe USING fts5(text,tokenize='trigram');
                INSERT INTO trigram_probe(text) VALUES ('C++ C#');",
            )
            .is_ok();
        eprintln!(
            "bundled SQLite {}: trigram available={trigram}",
            rusqlite::version()
        );
        if trigram {
            let count: i64 = c.query_row(
                "SELECT count(*) FROM trigram_probe WHERE trigram_probe MATCH '\"C#\"'",
                [],
                |r| r.get(0),
            )?;
            assert_eq!(count, 0);
        }
        Ok(())
    })
    .unwrap();
    for query in [
        "C++",
        "C#",
        "std::vector",
        "foo.bar()",
        "/api/v1/models",
        "p-value",
        "x[:, 1]",
        r"100%_\literal",
    ] {
        let content = format!(
            "{} exact {query} here {}",
            "prefix ".repeat(40),
            "suffix ".repeat(40)
        );
        let message = insert_message(
            &database, &chat.id, "user", &content, "complete", None, None,
        )
        .unwrap();
        let results = search_conversations(&database, query, false, 200, 0).unwrap();
        let hits: Vec<_> = results
            .iter()
            .filter(|r| r.message_id.as_deref() == Some(&message.id))
            .collect();
        assert_eq!(hits.len(), 1, "{query}");
        assert!(
            hits[0].snippet.contains(query),
            "{query}: {}",
            hits[0].snippet
        );
    }
    let decoy = insert_message(
        &database,
        &chat.id,
        "user",
        r"100ZZZqliteral and C language",
        "complete",
        None,
        None,
    )
    .unwrap();
    let escaped = search_conversations(&database, r"%_\", false, 200, 0).unwrap();
    assert!(!escaped
        .iter()
        .any(|r| r.message_id.as_deref() == Some(&decoy.id)));
    assert_eq!(
        search_conversations(&database, "C++", false, 1, 0)
            .unwrap()
            .len(),
        1
    );
    assert!(search_conversations(&database, "C++", false, 50, 200)
        .unwrap()
        .is_empty());
}

#[test]
fn search_indexes_v07_history_and_tracks_all_mutations() {
    let database = memory_database();
    let chat = fixture_chat(&database);
    let message = insert_message(
        &database,
        &chat.id,
        "assistant",
        "Café eigenvectors and stochastic matrices",
        "complete",
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        search_conversations(&database, "cafe eigen", false, 50, 0).unwrap()[0]
            .message_id
            .as_deref(),
        Some(message.id.as_str())
    );
    with_db(&database, |c| {
            c.execute("UPDATE conversations SET title='Spectral analysis' WHERE id=?1",[&chat.id])?;
            c.execute("INSERT INTO attachments(id,original_name,mime_type,kind,storage_name,size_bytes,sha256,created_at) VALUES ('f','matrix-notes.md','text/markdown','text','f',0,'hash','2026-10-07')",[])?;
            c.execute("INSERT INTO message_attachments VALUES (?1,'f',0)",[&message.id])?;
            Ok(())
        }).unwrap();
    assert_eq!(
        search_conversations(&database, "spectral", false, 50, 0).unwrap()[0].category,
        "metadata"
    );
    assert_eq!(
        search_conversations(&database, "matrix notes", false, 50, 0).unwrap()[0].category,
        "attachment"
    );
    let folder = save_folder(&database, None, "Linear algebra".into()).unwrap();
    with_db(&database, |c| {
        c.execute(
            "UPDATE conversations SET folder_id=?2 WHERE id=?1",
            params![chat.id, folder.id],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(!search_conversations(&database, "algebra", false, 50, 0)
        .unwrap()
        .is_empty());
    save_folder(&database, Some(folder.id.clone()), "Probability".into()).unwrap();
    assert!(search_conversations(&database, "algebra", false, 50, 0)
        .unwrap()
        .is_empty());
    assert!(
        !search_conversations(&database, "probability", false, 50, 0)
            .unwrap()
            .is_empty()
    );
    let assistant = save_assistant(
        &database,
        AssistantInput {
            id: None,
            name: "Tutor".into(),
            description: "".into(),
            avatar: "".into(),
            instructions: "".into(),
            provider_id: "openrouter".into(),
            model_id: "fixture".into(),
            generation_settings: json!({}),
        },
    )
    .unwrap();
    with_db(&database, |c| {
        c.execute(
            "UPDATE conversations SET assistant_id=?2 WHERE id=?1",
            params![chat.id, assistant.id],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(!search_conversations(&database, "tutor", false, 50, 0)
        .unwrap()
        .is_empty());
    with_db(&database, |c| {
        c.execute(
            "UPDATE assistants SET name='Lecturer' WHERE id=?1",
            [&assistant.id],
        )?;
        c.execute(
            "UPDATE messages SET content='Revised answer' WHERE id=?1",
            [&message.id],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(search_conversations(&database, "tutor", false, 50, 0)
        .unwrap()
        .is_empty());
    assert!(!search_conversations(&database, "lecturer", false, 50, 0)
        .unwrap()
        .is_empty());
    assert!(
        search_conversations(&database, "eigenvectors", false, 50, 0)
            .unwrap()
            .is_empty()
    );
    assert!(!search_conversations(&database, "revised", false, 50, 0)
        .unwrap()
        .is_empty());
    let branch = branch_conversation(&database, &chat.id, &message.id).unwrap();
    delete_conversation(&database, &chat.id).unwrap();
    assert_eq!(
        search_conversations(&database, "revised", false, 50, 0).unwrap()[0].conversation_id,
        branch.id
    );
    with_db(&database, |c| {
        c.execute(
            "DELETE FROM message_attachments WHERE attachment_id='f'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    assert!(
        search_conversations(&database, "matrix notes", false, 50, 0)
            .unwrap()
            .is_empty()
    );
    assert!(search_conversations(&database, "\" OR * NEAR(", false, 50, 0).is_ok());
    delete_conversation(&database, &branch.id).unwrap();
    assert!(search_conversations(&database, "revised", false, 50, 0)
        .unwrap()
        .is_empty());
    with_db(&database, |c| {
        c.execute(
            "INSERT INTO conversation_fts(conversation_fts, rank) VALUES ('integrity-check',1)",
            [],
        )?;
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
