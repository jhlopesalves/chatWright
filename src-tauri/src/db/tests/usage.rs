use crate::db::test_support::{finish_web, web_fixture};
use crate::db::{create_conversation, insert_message, new_id, now, open, usage, with_db};
use rusqlite::params;

#[test]
fn web_usage_counts_actual_calls_and_cost_components_once_including_partial_failures() {
    let path = std::env::temp_dir().join(format!("personal-chat-web-usage-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
    let mut known = web_fixture("openai");
    known.search_calls = Some(2);
    known.cost.estimated_cost_usd = Some(0.02);
    let mut router = web_fixture("openrouter");
    router.cost = crate::web::WebCost {
        included_in_reported_total: true,
        unknown: true,
        ..Default::default()
    };
    let unused = crate::web::WebResult {
        enabled: true,
        search_calls: Some(0),
        fetch_calls: Some(0),
        ..Default::default()
    };
    let mut partial = web_fixture("openai");
    partial.cost.unknown = true; // Known tool fee; model cost unavailable.
    let mut failed = web_fixture("openai");
    failed.cost = crate::web::WebCost {
        unknown: true,
        ..Default::default()
    };
    let unconfirmed = crate::web::WebResult {
        enabled: true,
        cost: crate::web::WebCost {
            unknown: true,
            ..Default::default()
        },
        ..Default::default()
    };
    for (provider, status, web, reported, estimated) in [
        ("openai", "complete", &known, None, Some(0.026)),
        ("openrouter", "complete", &router, Some(0.07), None),
        ("openai", "complete", &unused, None, Some(0.002)),
        ("openai", "partial", &partial, None, Some(0.01)),
        ("openai", "failed", &failed, None, None),
        ("openrouter", "partial", &unconfirmed, None, None),
        // A known zero tool component is not a known zero total when model
        // usage is unavailable, even if no search actually occurred.
        ("openai", "complete", &unconfirmed, None, Some(0.0)),
    ] {
        let answer = insert_message(
            &database,
            &chat.id,
            "assistant",
            "",
            "partial",
            Some(provider),
            Some("model"),
        )
        .unwrap();
        finish_web(&database, &answer, status, web, reported, estimated).unwrap();
    }
    let totals = usage(&database, "conversation", Some(&chat.id), None, None).unwrap();
    assert!((totals.cost_usd - 0.108).abs() < 1e-12);
    assert_eq!(totals.reported_cost_usd, 0.07);
    assert!((totals.estimated_cost_usd - 0.038).abs() < 1e-12);
    assert_eq!(totals.web_search_count, 5);
    assert_eq!(totals.web_response_count, 4);
    assert_eq!(totals.web_enabled_response_count, 7);
    assert_eq!(totals.reported_web_cost_usd, 0.0);
    assert_eq!(totals.estimated_web_cost_usd, 0.03);
    assert_eq!(totals.unknown_web_cost_count, 5);
    assert_eq!(totals.inseparable_web_cost_count, 1);
    assert_eq!(totals.unknown_cost_count, 4);
    assert_eq!(totals.prompt_tokens, 70);
    assert_eq!(totals.completion_tokens, 28);
    assert_eq!(
        totals.cost_usd,
        totals.reported_cost_usd + totals.estimated_cost_usd
    );
    let monthly = usage(
        &database,
        "month",
        None,
        Some("2000-01-01T00:00:00Z"),
        Some("2100-01-01T00:00:00Z"),
    )
    .unwrap();
    assert_eq!(monthly.cost_usd, totals.cost_usd);
    assert_eq!(monthly.web_search_count, totals.web_search_count);
    assert_eq!(
        totals
            .by_model
            .iter()
            .map(|route| route.web_search_count)
            .sum::<i64>(),
        5
    );
    drop(database);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn web_usage_respects_the_same_local_calendar_boundaries_as_model_cost() {
    let path = std::env::temp_dir().join(format!("personal-chat-web-period-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let chat = create_conversation(&database, None, Some(("openai", "model"))).unwrap();
    let web = web_fixture("openai");
    for timestamp in [
        "2026-10-01T02:59:59.999Z",
        "2026-10-01T03:00:00Z",
        "2026-10-02T03:00:00Z",
    ] {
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
        finish_web(&database, &answer, "complete", &web, None, Some(0.016)).unwrap();
        with_db(&database, |c| {
            c.execute(
                "UPDATE messages SET created_at=?2 WHERE id=?1",
                params![answer.id, timestamp],
            )?;
            Ok(())
        })
        .unwrap();
    }
    let totals = usage(
        &database,
        "day",
        None,
        Some("2026-10-01T00:00:00-03:00"),
        Some("2026-10-01T23:59:59.999-03:00"),
    )
    .unwrap();
    assert_eq!(totals.cost_usd, 0.016);
    assert_eq!(totals.estimated_web_cost_usd, 0.01);
    assert_eq!(totals.web_search_count, 1);
    assert_eq!(totals.web_response_count, 1);
    assert_eq!(totals.prompt_tokens, 10);
    drop(database);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn calendar_usage_obeys_explicit_local_boundaries_and_excludes_future_and_partial_rows() {
    let path = std::env::temp_dir().join(format!("personal-chat-period-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    let chat = create_conversation(&database, None, Some(("openrouter", "same"))).unwrap();
    with_db(&database, |c| {
            for (id, timestamp, status, source, reported, estimated, legacy) in [
                ("before", "2026-10-01T02:59:59.999+00:00", "complete", Some("provider-reported"), Some(10.0), None, Some(10.0)),
                ("start", "2026-10-01T03:00:00+00:00", "complete", Some("provider-reported"), Some(0.2), None, Some(0.2)),
                ("estimate", "2026-10-01T04:00:00.123+00:00", "complete", Some("local-estimate"), None, Some(0.1), Some(0.1)),
                ("unknown", "2026-10-01T05:00:00+00:00", "complete", None, None, None, Some(99.0)),
                ("future", "2026-10-01T13:00:00+00:00", "complete", Some("provider-reported"), Some(10.0), None, Some(10.0)),
                ("partial", "2026-10-01T06:00:00+00:00", "partial", Some("provider-reported"), Some(10.0), None, Some(10.0)),
            ] {
                let provider = if source == Some("local-estimate") { "openai" } else { "openrouter" };
                c.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,provider_id,model_id,prompt_tokens,completion_tokens,reasoning_tokens,cached_input_tokens,cache_write_input_tokens,cost_source,reported_cost_usd,estimated_cost_usd,cost_usd)
                    VALUES (?1,?2,'assistant','Answer',?3,?4,?5,'same',100,20,5,30,10,?6,?7,?8,?9)",
                    params![id,chat.id,status,timestamp,provider,source,reported,estimated,legacy])?;
            }
            Ok(())
        }).unwrap();
    for scope in ["day", "month"] {
        let totals = usage(
            &database,
            scope,
            None,
            Some("2026-10-01T00:00:00-03:00"),
            Some("2026-10-01T12:00:00.000Z"),
        )
        .unwrap();
        assert_eq!(totals.prompt_tokens, 300);
        assert_eq!(totals.completion_tokens, 60);
        assert_eq!(totals.reasoning_tokens, 15);
        assert_eq!(totals.cached_input_tokens, 90);
        assert_eq!(totals.cache_write_input_tokens, 30);
        assert_eq!(totals.unknown_cost_count, 1);
        assert!((totals.cost_usd - 0.3).abs() < 1e-10);
        assert_eq!(
            totals.cost_usd,
            totals.reported_cost_usd + totals.estimated_cost_usd
        );
        assert_eq!(totals.by_model.len(), 2);
        assert_eq!(totals.by_model[0].provider_id, "openrouter");
        assert_eq!(totals.by_model[1].provider_id, "openai");
    }
    assert!(usage(&database, "day", None, None, None).is_err());
    assert!(usage(&database, "month", None, Some("not-a-date"), Some(&now())).is_err());
    assert!(usage(
        &database,
        "day",
        None,
        Some("2026-10-02T00:00:00Z"),
        Some("2026-10-01T00:00:00Z")
    )
    .is_err());
    assert!(usage(&database, "conversation", None, None, None).is_err());
    let _ = std::fs::remove_file(path);
}
