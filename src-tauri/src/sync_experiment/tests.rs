use super::exchange::{synchronise, SnapshotTransport};
use super::*;
use transport::Firebase;

static EMULATOR_TEST: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn temporary_store() -> (PathBuf, Db) {
    let root = std::env::temp_dir().join(format!("chatwright-firebase-{}", db::new_id()));
    let directory = isolated_directory(&root).unwrap();
    let database = db::open(&directory.join("personal-chat.sqlite3")).unwrap();
    (root, database)
}

#[tokio::test]
async fn endpoint_allowlist_rejects_production_and_path_injection() {
    for host in [
        "firestore.googleapis.com",
        "localhost",
        "127.0.0.1:8080/evil",
        "example.org",
    ] {
        assert!(Firebase::sign_in(host, "owner", false).await.is_err());
    }
}

#[test]
fn isolated_store_refuses_unmarked_existing_data() {
    let root = std::env::temp_dir().join(format!("chatwright-guard-{}", db::new_id()));
    let directory = root.join("synthetic-sync-v2");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("existing.txt"), b"preserve").unwrap();
    assert!(isolated_directory(&root).is_err());
    assert_eq!(
        std::fs::read(directory.join("existing.txt")).unwrap(),
        b"preserve"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// Requires the real Firebase Auth + Firestore emulators and repository rules.
/// Deliberately ignored in ordinary checks, never replaced by a mock transport.
#[tokio::test]
#[ignore = "requires Firebase emulators: experiments/firebase-sync/firebase.json"]
async fn real_emulators_reject_divergence_and_enforce_user_boundaries() {
    let _emulator = EMULATOR_TEST.lock().await;
    let owner = Firebase::sign_in("127.0.0.1", "owner", false)
        .await
        .unwrap();
    let same = Firebase::sign_in("127.0.0.1", "owner", false)
        .await
        .unwrap();
    let other = Firebase::sign_in("127.0.0.1", "other", false)
        .await
        .unwrap();
    assert_eq!(owner.uid, same.uid);
    assert_ne!(owner.uid, other.uid);
    let (path_a, a) = temporary_store();
    let (path_b, b) = temporary_store();
    let mut base = fixture();
    base.id = db::new_id();
    portable::apply(&a, &base).unwrap();
    synchronise(&a, &owner, &base.id).await.unwrap();
    synchronise(&b, &same, &base.id).await.unwrap();
    assert_eq!(
        portable::export(&a, &base.id).unwrap(),
        portable::export(&b, &base.id).unwrap()
    );
    let url = owner.document_url(&base.id).unwrap();
    let envelope =
        json!({"fields":{"version":{"integerValue":"2"},"payload":{"stringValue":"{}"}}});
    for method in [reqwest::Method::GET, reqwest::Method::PATCH] {
        let mut anon = owner.client.request(method.clone(), &url);
        let mut alien = other.authenticated(method.clone(), url.clone());
        if method == reqwest::Method::PATCH {
            anon = anon.json(&envelope);
            alien = alien.json(&envelope);
        }
        assert_eq!(
            anon.send().await.unwrap().status(),
            reqwest::StatusCode::FORBIDDEN
        );
        assert_eq!(
            alien.send().await.unwrap().status(),
            reqwest::StatusCode::FORBIDDEN
        );
    }
    for forbidden in [
        format!("{}/outside/{}", owner.base, base.id),
        format!("{}/users/{}/private/{}", owner.base, owner.uid, base.id),
    ] {
        for method in [reqwest::Method::GET, reqwest::Method::PATCH] {
            assert_eq!(
                owner
                    .authenticated(method.clone(), forbidden.clone())
                    .json(&envelope)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                reqwest::StatusCode::FORBIDDEN
            );
        }
    }
    assert_eq!(
        owner
            .authenticated(reqwest::Method::DELETE, url.clone())
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::FORBIDDEN
    );
    assert_eq!(
        owner
            .authenticated(
                reqwest::Method::GET,
                format!("{}/users/{}/conversations", owner.base, owner.uid)
            )
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::FORBIDDEN
    );
    let invalid_envelope =
        json!({"fields":{"version":{"integerValue":"1"},"payload":{"stringValue":"{}"}}});
    assert_eq!(
        owner
            .authenticated(reqwest::Method::PATCH, url.clone())
            .json(&invalid_envelope)
            .send()
            .await
            .unwrap()
            .status(),
        reqwest::StatusCode::FORBIDDEN
    );

    // Local offline edits use separate identities and timestamps. A real refused
    // socket proves transport failure cannot remove those committed local rows.
    let mut left = base.clone();
    let mut right = base.clone();
    for (data, id, time, text) in [
        (
            &mut left,
            db::new_id(),
            "2026-11-10T10:00:02.000000000Z",
            "Ubuntu offline",
        ),
        (
            &mut right,
            db::new_id(),
            "2026-11-10T10:00:03.000000000Z",
            "Android-like store offline",
        ),
    ] {
        let mut message = base.messages[0].clone();
        message.id = id;
        message.created_at = time.into();
        message.content = text.into();
        message.position = data.messages.len() as i64;
        message.predecessor_id = data.messages.last().map(|message| message.id.clone());
        data.messages.push(message);
        data.updated_at = time.into();
    }
    for (database, data) in [(&a, &left), (&b, &right)] {
        let mut connection = database.lock().unwrap();
        let tx = connection.transaction().unwrap();
        insert_local(&tx, &base.id, data.messages.last().unwrap()).unwrap();
        tx.execute(
            "UPDATE conversations SET updated_at=?2 WHERE id=?1",
            params![base.id, data.updated_at],
        )
        .unwrap();
        tx.commit().unwrap();
        drop(connection);
        assert_acquisition_at(
            database,
            &base.id,
            &[("imported", false), ("imported", false), ("local", true)],
        );
    }
    assert!(Firebase::sign_in("127.0.0.1", "owner", true).await.is_err());
    assert_eq!(portable::export(&b, &base.id).unwrap(), Some(right.clone()));

    // Both clients read the same revision, proving the stale write is rejected.
    let stale = owner.fetch(&base.id).await.unwrap().unwrap();
    assert!(owner.publish(&left, Some(&stale.revision)).await.unwrap());
    assert!(!same.publish(&right, Some(&stale.revision)).await.unwrap());
    // V2 rejects the competing continuation that Campaign 02B unioned.
    for _ in 0..2 {
        assert!(synchronise(&b, &same, &base.id)
            .await
            .unwrap_err()
            .contains("Conflict"));
        assert_eq!(portable::export(&b, &base.id).unwrap(), Some(right.clone()));
        assert_eq!(owner.fetch(&base.id).await.unwrap().unwrap().data, left);
    }
    synchronise(&a, &owner, &base.id).await.unwrap();
    let converged = portable::export(&a, &base.id).unwrap().unwrap();
    assert_eq!(converged, left);
    // A third store can still retrieve the compatible linear snapshot.
    let (path_c, c) = temporary_store();
    assert_eq!(synchronise(&c, &same, &base.id).await.unwrap(), converged);
    let mut conflict = converged.clone();
    conflict.messages[0].content = "Divergent same ID".into();
    let snapshot = owner.fetch(&base.id).await.unwrap().unwrap();
    assert!(owner
        .publish(&conflict, Some(&snapshot.revision))
        .await
        .unwrap());
    assert!(synchronise(&a, &owner, &base.id)
        .await
        .unwrap_err()
        .contains("Conflict"));
    assert_eq!(
        portable::export(&a, &base.id).unwrap(),
        Some(converged.clone())
    );
    // A valid envelope can contain invalid domain JSON; import still rejects it.
    assert!(owner
        .authenticated(reqwest::Method::PATCH, url)
        .json(&envelope)
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    assert!(synchronise(&b, &same, &base.id).await.is_err());
    assert_eq!(portable::export(&b, &base.id).unwrap(), Some(right));
    // Remote success followed by local import failure is retryable. Force a
    // failure after the first insert and check the transaction left no rows.
    let mut retry = fixture();
    retry.id = db::new_id();
    retry.messages[0].id = db::new_id();
    retry.messages[1].id = db::new_id();
    retry.messages[1].predecessor_id = Some(retry.messages[0].id.clone());
    assert!(owner.publish(&retry, None).await.unwrap());
    let (_, retry_db) = temporary_store();
    retry_db
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_synthetic_assistant BEFORE INSERT ON messages
         WHEN new.role='assistant' BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;",
        )
        .unwrap();
    assert!(synchronise(&retry_db, &owner, &retry.id).await.is_err());
    assert!(db::list_conversations(&retry_db).unwrap().is_empty());
    retry_db
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_synthetic_assistant")
        .unwrap();
    assert_eq!(
        synchronise(&retry_db, &owner, &retry.id).await.unwrap(),
        retry
    );
    println!("Firebase proof: conversation={} stores={},{} messages=3 competing_heads=rejected compatible_store={} same_uid=true cross_user=403 anonymous=403 outside=403 stale_write=rejected conflict=preserved invalid=preserved",base.id,path_a.display(),path_b.display(),path_c.display());
}

fn assert_acquisition_at(db: &Db, conversation: &str, expected: &[(&str, bool)]) {
    let messages = db::list_messages(db, conversation).unwrap();
    assert_eq!(messages.len(), expected.len());
    for (index, (message, (provenance, usage_local))) in messages.iter().zip(expected).enumerate() {
        assert_eq!(
            (message.provenance.as_str(), message.usage_local),
            (*provenance, *usage_local)
        );
        assert_eq!(message.position, index as i64);
        assert_eq!(
            message.predecessor_id,
            index.checked_sub(1).map(|i| messages[i].id.clone())
        );
        assert!(!message.history_copy);
        assert!(
            message.prompt_tokens.is_none()
                && message.completion_tokens.is_none()
                && message.cost_usd.is_none()
        );
        assert!(message.reported_cost_usd.is_none() && message.estimated_cost_usd.is_none());
    }
    let usage = db::usage(db, "conversation", Some(conversation), None, None).unwrap();
    assert_eq!(
        (usage.prompt_tokens, usage.completion_tokens, usage.cost_usd),
        (0, 0, 0.0)
    );
}

fn assert_acquisition(db: &Db, expected: &[(&str, bool)]) {
    assert_acquisition_at(db, CONVERSATION, expected);
}

#[test]
fn synthetic_local_creation_remote_acquisition_idempotency_conflict_and_restart() {
    let (path_u, mut ubuntu) = temporary_store();
    let (path_a, mut android) = temporary_store();
    seed(&ubuntu).unwrap();
    seed(&ubuntu).unwrap();
    append(&ubuntu, "ubuntu").unwrap();
    append(&ubuntu, "ubuntu").unwrap();
    let outgoing = portable::export(&ubuntu, CONVERSATION).unwrap().unwrap();
    assert_acquisition(&ubuntu, &[("local", true); 3]);
    portable::apply(&android, &outgoing).unwrap();
    assert_acquisition(&android, &[("imported", false); 3]);
    append(&android, "android").unwrap();
    let outgoing = portable::export(&android, CONVERSATION).unwrap().unwrap();
    for _ in 0..2 {
        portable::apply(&ubuntu, &outgoing).unwrap();
        portable::apply(&android, &outgoing).unwrap();
        seed(&ubuntu).unwrap();
        seed(&android).unwrap(); // Never relabel received seed records as local.
        append(&ubuntu, "android").unwrap(); // Repeated action also preserves import.
        assert_acquisition(
            &ubuntu,
            &[
                ("local", true),
                ("local", true),
                ("local", true),
                ("imported", false),
            ],
        );
        assert_acquisition(
            &android,
            &[
                ("imported", false),
                ("imported", false),
                ("imported", false),
                ("local", true),
            ],
        );
        assert_eq!(
            portable::export(&ubuntu, CONVERSATION).unwrap(),
            Some(outgoing.clone())
        );
        assert_eq!(
            portable::export(&android, CONVERSATION).unwrap(),
            Some(outgoing.clone())
        );
        drop(ubuntu);
        drop(android);
        ubuntu = db::open(
            &isolated_directory(&path_u)
                .unwrap()
                .join("personal-chat.sqlite3"),
        )
        .unwrap();
        android = db::open(
            &isolated_directory(&path_a)
                .unwrap()
                .join("personal-chat.sqlite3"),
        )
        .unwrap();
    }

    let (_, left) = temporary_store();
    let (_, right) = temporary_store();
    seed(&left).unwrap();
    portable::apply(&right, &fixture()).unwrap();
    append(&left, "ubuntu").unwrap();
    append(&right, "android").unwrap();
    let l = portable::export(&left, CONVERSATION).unwrap().unwrap();
    let r = portable::export(&right, CONVERSATION).unwrap().unwrap();
    for _ in 0..2 {
        assert!(portable::apply(&left, &r).unwrap_err().contains("Conflict"));
        assert!(portable::apply(&right, &l)
            .unwrap_err()
            .contains("Conflict"));
        assert_eq!(
            portable::export(&left, CONVERSATION).unwrap(),
            Some(l.clone())
        );
        assert_eq!(
            portable::export(&right, CONVERSATION).unwrap(),
            Some(r.clone())
        );
        assert_acquisition(&left, &[("local", true); 3]);
        assert_acquisition(
            &right,
            &[("imported", false), ("imported", false), ("local", true)],
        );
    }
}

#[tokio::test]
#[ignore = "requires Firebase emulators: experiments/firebase-sync/firebase.json"]
async fn real_emulators_preserve_local_and_remote_acquisition() {
    let _emulator = EMULATOR_TEST.lock().await;
    let transport = Firebase::sign_in("127.0.0.1", "owner", false)
        .await
        .unwrap();
    let (_, ubuntu) = temporary_store();
    let (_, android) = temporary_store();
    let mut data = fixture();
    data.id = db::new_id();
    {
        let mut connection = ubuntu.lock().unwrap();
        let tx = connection.transaction().unwrap();
        tx.execute("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6)",
            params![data.id,data.title,data.provider_id,data.model_id,data.created_at,data.updated_at]).unwrap();
        for message in &data.messages {
            insert_local(&tx, &data.id, message).unwrap();
        }
        tx.commit().unwrap();
    }
    synchronise(&ubuntu, &transport, &data.id).await.unwrap();
    synchronise(&android, &transport, &data.id).await.unwrap();
    assert_acquisition_at(&ubuntu, &data.id, &[("local", true); 2]);
    assert_acquisition_at(&android, &data.id, &[("imported", false); 2]);
    let mut next = data.messages[0].clone();
    next.id = db::new_id();
    next.content = "Locally created Android continuation".into();
    {
        let mut connection = android.lock().unwrap();
        let tx = connection.transaction().unwrap();
        insert_local(&tx, &data.id, &next).unwrap();
        tx.commit().unwrap();
    }
    for _ in 0..2 {
        synchronise(&android, &transport, &data.id).await.unwrap();
        synchronise(&ubuntu, &transport, &data.id).await.unwrap();
        assert_eq!(
            portable::export(&ubuntu, &data.id).unwrap(),
            portable::export(&android, &data.id).unwrap()
        );
        assert_acquisition_at(
            &ubuntu,
            &data.id,
            &[("local", true), ("local", true), ("imported", false)],
        );
        assert_acquisition_at(
            &android,
            &data.id,
            &[("imported", false), ("imported", false), ("local", true)],
        );
    }
}

#[test]
fn synthetic_seed_failure_is_atomic_and_local_identity_collision_is_preserved() {
    let (_, database) = temporary_store();
    database.lock().unwrap().execute_batch("CREATE TRIGGER fail_lab_seed BEFORE INSERT ON messages WHEN NEW.role='assistant' BEGIN SELECT RAISE(ABORT,'synthetic seed failure'); END").unwrap();
    assert!(seed(&database).is_err());
    assert!(db::list_conversations(&database).unwrap().is_empty());
    database
        .lock()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_lab_seed")
        .unwrap();
    seed(&database).unwrap();
    {
        let mut connection = database.lock().unwrap();
        let tx = connection.transaction().unwrap();
        let mut collision = fixture().messages.remove(0);
        collision.id = "44444444-4444-4444-8444-444444444444".into();
        collision.content = "Different already committed local content".into();
        insert_local(&tx, CONVERSATION, &collision).unwrap();
        tx.commit().unwrap();
    }
    let before = portable::export(&database, CONVERSATION).unwrap();
    assert!(append(&database, "ubuntu")
        .unwrap_err()
        .contains("Conflict"));
    assert_eq!(portable::export(&database, CONVERSATION).unwrap(), before);
    assert_acquisition(&database, &[("local", true); 3]);
}
