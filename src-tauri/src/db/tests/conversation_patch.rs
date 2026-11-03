use crate::db::{self, test_support::memory_database};
use serde_json::json;

#[test]
fn conversation_patch_preserves_independent_mutations_and_only_writes_supplied_fields() {
    let db = memory_database();
    let folder = db::save_folder(&db, None, "Folder".into()).unwrap();
    for (first, second, protected) in [
        (
            json!({"pinned":true}),
            json!({"providerId":"openrouter","modelId":"new"}),
            "pinned",
        ),
        (
            json!({"archived":true}),
            json!({"title":"Renamed"}),
            "archived",
        ),
        (
            json!({"folderId":folder.id}),
            json!({"generationSettings":{"temperature":0.4}}),
            "folder_id",
        ),
    ] {
        let chat = db::create_conversation(&db, None, Some(("openai", "fixture"))).unwrap();
        // Both patches are specified from the same original state. A trigger
        // observes the SQL write footprint: even assigning an unchanged stale
        // value to an unrelated column would fail deterministically here.
        let first_patch = serde_json::from_value(first.clone()).unwrap();
        let second_patch = serde_json::from_value(second.clone()).unwrap();
        db::update_conversation(&db, &chat.id, first_patch).unwrap();
        db::with_db(&db, |c| c.execute_batch(&format!("CREATE TRIGGER protect_patch BEFORE UPDATE OF {protected} ON conversations BEGIN SELECT RAISE(ABORT, 'unrelated field written'); END;"))).unwrap();
        let updated = db::update_conversation(&db, &chat.id, second_patch).unwrap();
        let actual = serde_json::to_value(updated).unwrap();
        for (key, value) in first
            .as_object()
            .unwrap()
            .iter()
            .chain(second.as_object().unwrap())
        {
            assert_eq!(&actual[key], value, "{key} must survive");
        }
        db::with_db(&db, |c| c.execute_batch("DROP TRIGGER protect_patch")).unwrap();
    }
}

#[test]
fn route_preference_failure_cannot_reject_an_authoritative_route_patch() {
    let db = memory_database();
    let chat = db::create_conversation(&db, None, Some(("openai", "fixture"))).unwrap();
    db::with_db(&db, |c| c.execute_batch("CREATE TRIGGER reject_route BEFORE INSERT ON settings WHEN NEW.key='quick_chat_route' BEGIN SELECT RAISE(ABORT, 'route preference unavailable'); END;")).unwrap();
    let updated = db::update_conversation(
        &db,
        &chat.id,
        serde_json::from_value(json!({"providerId":"openrouter","modelId":"new"})).unwrap(),
    )
    .unwrap();
    db::remember_quick_route(&db, &updated);
    assert_eq!(updated.provider_id, "openrouter");
    assert_eq!(db::get_conversation(&db, &chat.id).unwrap().model_id, "new");
    assert!(db::setting(&db, "quick_chat_route").unwrap().is_none());
}
