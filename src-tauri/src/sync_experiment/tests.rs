use super::exchange::{synchronise, SnapshotTransport};
use super::*;
use transport::Firebase;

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
    portable::apply(&a, &left).unwrap();
    portable::apply(&b, &right).unwrap();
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
