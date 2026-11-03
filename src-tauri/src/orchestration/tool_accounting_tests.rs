use super::*;

fn assert_tiers(tiers: &[Option<&str>], expected: Option<&str>) {
    let mut totals = Totals::new();
    for tier in tiers {
        totals.add(
            "openrouter",
            None,
            &mut Completion {
                service_tier: tier.map(str::to_owned),
                prompt_tokens: Some(10),
                completion_tokens: Some(5),
                reasoning_tokens: Some(2),
                cached_input_tokens: Some(3),
                cache_write_input_tokens: Some(1),
                total_tokens: Some(15),
                cost: Some(0.25),
                ..Default::default()
            },
        );
    }
    let result = totals.finish(None, None, None);
    assert_eq!(result.completion.service_tier.as_deref(), expected);
    assert_eq!(result.accounting.service_tier.as_deref(), expected);
    let n = tiers.len() as i64;
    assert_eq!(result.completion.prompt_tokens, Some(10 * n));
    assert_eq!(result.completion.completion_tokens, Some(5 * n));
    assert_eq!(result.completion.reasoning_tokens, Some(2 * n));
    assert_eq!(result.accounting.cached_input_tokens, Some(3 * n));
    assert_eq!(result.accounting.cache_write_input_tokens, Some(n));
    assert_eq!(result.accounting.total_tokens, Some(15 * n));
    assert_eq!(result.accounting.reported_cost_usd, Some(0.25 * n as f64));
}

#[test]
fn single_default_tier() {
    assert_tiers(&[Some("default")], Some("default"));
}
#[test]
fn repeated_default_tiers() {
    assert_tiers(&[Some("default"), Some("default")], Some("default"));
}
#[test]
fn different_known_tiers_are_mixed() {
    assert_tiers(&[Some("default"), Some("flex")], Some("mixed"));
}
#[test]
fn all_missing_tiers_remain_unknown() {
    assert_tiers(&[None, None], None);
}
#[test]
fn partially_unknown_tiers_do_not_claim_uniform_service() {
    // A missing tier keeps the aggregate unknown, in either order and even
    // after further identical known turns. Known disagreement still proves mixed.
    assert_tiers(&[Some("default"), None], None);
    assert_tiers(&[None, Some("default"), Some("default")], None);
    assert_tiers(&[Some("default"), None, Some("flex")], Some("mixed"));
}
#[test]
fn three_or_more_identical_tiers_preserve_the_tier() {
    assert_tiers(&[Some("default"); 4], Some("default"));
}
#[test]
fn three_or_more_disagreeing_tiers_remain_mixed() {
    assert_tiers(
        &[
            Some("default"),
            Some("flex"),
            Some("default"),
            Some("default"),
        ],
        Some("mixed"),
    );
}
