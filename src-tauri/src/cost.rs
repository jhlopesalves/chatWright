use serde_json::{json, Value};

use crate::db::Model;
use crate::providers::shared::Completion;

/// Historical accounting is saved once, using the catalogue/pricing knowledge
/// available when the response completed.
pub struct Accounting {
    pub cached_input_tokens: Option<i64>,
    pub cache_write_input_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub service_tier: Option<String>,
    pub reported_cost_usd: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
    pub cost_source: Option<String>,
    pub pricing_snapshot: Option<Value>,
}

fn rate(pricing: &Value, key: &str, per_token: bool) -> Option<f64> {
    let value = pricing.get(key)?;
    let number = value.as_f64().or_else(|| value.as_str()?.parse().ok())?;
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    Some(if per_token {
        number
    } else {
        number / 1_000_000.0
    })
}

pub fn estimate(completion: &Completion, pricing: &Value, per_token: bool) -> Option<(f64, Value)> {
    let input = completion.prompt_tokens.filter(|n| *n >= 0)?;
    let output = completion.completion_tokens.filter(|n| *n >= 0)?;
    let cached = completion.cached_input_tokens.filter(|n| *n >= 0)?;
    let write = completion.cache_write_input_tokens.filter(|n| *n >= 0)?;
    let ordinary = input.checked_sub(cached)?.checked_sub(write)?;
    if ordinary < 0 {
        return None;
    }
    if completion
        .reasoning_tokens
        .is_some_and(|n| n < 0 || n > output)
    {
        return None;
    }
    if completion
        .total_tokens
        .is_some_and(|n| n < 0 || n != input.checked_add(output).unwrap_or(-1))
    {
        return None;
    }

    // Ancillary per-request/image fees and malformed rules cannot be recovered
    // from token buckets. Retain unknown cost rather than undercounting them.
    if pricing
        .get("overrides")
        .is_some_and(|rules| !rules.is_array())
        || (per_token
            && ["request", "image"]
                .iter()
                .any(|key| pricing.get(key).is_some() && rate(pricing, key, true) != Some(0.0)))
    {
        return None;
    }

    // OpenRouter applies matching entries in array order, independently per
    // price field. We have no request instant for evaluating time schedules.
    let mut merged = pricing.clone();
    let mut override_applied = false;
    if per_token {
        if let Some(overrides) = pricing.get("overrides").and_then(Value::as_array) {
            for rule in overrides {
                let fields = rule.as_object()?;
                let threshold = match fields.get("min_prompt_tokens") {
                    Some(value) => Some(value.as_i64().filter(|n| *n >= 0)?),
                    None => None,
                };
                for (key, value) in fields {
                    match key.as_str() {
                        "min_prompt_tokens" => {}
                        "prompt" | "completion" | "input_cache_read" | "input_cache_write" => {
                            // A malformed published rate is not a missing rate.
                            rate(rule, key, true)?;
                            if threshold.is_none_or(|n| input > n) {
                                merged[key] = value.clone();
                                override_applied = true;
                            }
                        }
                        // Includes time-dependent and future conditions, and
                        // charges not recoverable from the available buckets.
                        _ => return None,
                    }
                }
            }
        }
    }
    let applied = if per_token {
        &merged
    } else if let Some(long) = pricing.get("longContext") {
        if input > long["threshold"].as_i64()? {
            long
        } else {
            pricing
        }
    } else {
        pricing
    };
    let ordinary_rate = rate(
        applied,
        if per_token { "prompt" } else { "input" },
        per_token,
    )?;
    let cached_rate = if cached == 0 {
        Some(0.0)
    } else {
        rate(
            applied,
            if per_token {
                "input_cache_read"
            } else {
                "cachedInput"
            },
            per_token,
        )
    }?;
    let write_rate = if write == 0 {
        Some(0.0)
    } else {
        rate(
            applied,
            if per_token {
                "input_cache_write"
            } else {
                "cacheWrite"
            },
            per_token,
        )
    }?;
    let output_rate = rate(
        applied,
        if per_token { "completion" } else { "output" },
        per_token,
    )?;
    let amount = ordinary as f64 * ordinary_rate
        + cached as f64 * cached_rate
        + write as f64 * write_rate
        + output as f64 * output_rate;
    if !amount.is_finite() {
        return None;
    }
    Some((
        amount,
        json!({"ordinaryInputTokens":ordinary,"cachedInputTokens":cached,
        "cacheWriteInputTokens":write,"outputTokens":output,"rates":applied,"unit":if per_token {"USD/token"} else {"USD/million tokens"},
        "longContextApplied":if per_token {override_applied} else {!std::ptr::eq(applied,pricing)}}),
    ))
}

fn model_account(provider: &str, model: Option<&Model>, done: &Completion) -> Accounting {
    let reported = done.cost.filter(|value| value.is_finite() && *value >= 0.0);
    let mut result = Accounting {
        cached_input_tokens: done.cached_input_tokens,
        cache_write_input_tokens: done.cache_write_input_tokens,
        total_tokens: done.total_tokens,
        service_tier: done.service_tier.clone(),
        reported_cost_usd: reported,
        estimated_cost_usd: None,
        cost_source: reported.map(|_| "provider-reported".into()),
        pricing_snapshot: None,
    };
    if reported.is_some() {
        return result;
    }
    let Some(model) = model else {
        return result;
    };
    let pricing = &model.metadata["pricing"];
    if !pricing.is_object() {
        return result;
    }
    if provider == "openai" && done.service_tier.as_deref() != Some("default") {
        return result;
    }
    if provider == "openrouter"
        && (pricing.get("internal_reasoning").is_some()
            || pricing.get("input_cache_write_1h").is_some())
    {
        return result;
    }
    if provider == "openrouter"
        && done
            .service_tier
            .as_deref()
            .is_some_and(|tier| tier != "default" && tier != "standard")
    {
        return result;
    }
    let Some((amount, applied)) = estimate(done, pricing, provider == "openrouter") else {
        return result;
    };
    result.estimated_cost_usd = Some(amount);
    result.cost_source = Some("local-estimate".into());
    result.pricing_snapshot = Some(
        json!({"providerId":provider,"modelId":model.id,"serviceTier":done.service_tier,
        "provenance":model.metadata["provenance"],"applied":applied}),
    );
    result
}

/// A reported total includes server-tool charges. Its web split remains unknown
/// unless separately supplied; published engine prices are never added to it.
pub fn web_account(
    provider: &str,
    model: Option<&Model>,
    done: &Completion,
) -> crate::web::WebCost {
    let mut result = done.web.cost.clone();
    if !done.web.enabled && !done.web.used {
        return result;
    }
    let total_reported = done
        .cost
        .is_some_and(|cost| cost.is_finite() && cost >= 0.0);
    result.included_in_reported_total = total_reported;
    if total_reported {
        result.estimated_cost_usd = None;
        result.unknown = result.reported_cost_usd.is_none()
            && (done.web.used
                || done.web.search_calls != Some(0)
                || done.web.fetch_calls != Some(0));
        return result;
    }
    if result.reported_cost_usd.is_some() {
        result.cost_source = Some("provider-reported".into());
        result.unknown |= model_account(provider, model, done)
            .estimated_cost_usd
            .is_none();
        return result;
    }
    let snapshot = result.pricing_snapshot.as_ref();
    let count = done.web.search_calls.filter(|count| *count >= 0);
    let amount = count.and_then(|count| {
        if count == 0 {
            return Some(0.0);
        }
        let rate = snapshot?
            .get("searchCallUsd")?
            .as_f64()
            .filter(|rate| rate.is_finite() && *rate >= 0.0)?;
        let cost = rate * count as f64;
        cost.is_finite().then_some(cost)
    });
    result.estimated_cost_usd = amount;
    result.cost_source = amount.map(|_| "local-estimate".into());
    result.unknown |= amount.is_none()
        || (provider == "openrouter"
            && done.web.fetch_calls.is_none()
            && !snapshot.is_some_and(|pricing| {
                pricing["fetchEngine"] == "openrouter" && pricing["fetchCallUsd"] == 0.0
            }))
        || done.error.is_some();
    // The pricing page documents fixed 8k input blocks for these models, but
    // does not establish how a Responses input bucket reconciles that block.
    // Preserve the known call fee; do not add speculative token surcharges.
    if provider == "openai" && count.is_some_and(|count| count > 0) {
        let id = done
            .model
            .as_deref()
            .or_else(|| model.map(|m| m.id.as_str()));
        if id.is_some_and(|id| {
            ["gpt-4o-mini", "gpt-4.1-mini"]
                .iter()
                .any(|alias| id == *alias || id.starts_with(&format!("{alias}-")))
        }) {
            result.unknown = true;
        }
    }
    // A separately known tool fee is only a partial request amount when the
    // model cost cannot be established (for example a binary router request).
    if model_account(provider, model, done)
        .estimated_cost_usd
        .is_none()
    {
        result.unknown = true;
    }
    result
}

pub fn account(provider: &str, model: Option<&Model>, done: &Completion) -> Accounting {
    let mut result = model_account(provider, model, done);
    if result.reported_cost_usd.is_some() || (!done.web.enabled && !done.web.used) {
        return result;
    }
    let web = web_account(provider, model, done);
    if let Some(reported) = web.reported_cost_usd {
        result.reported_cost_usd = Some(reported);
    }
    if let Some(amount) = web.estimated_cost_usd {
        // A known free tool component cannot establish a zero-priced request
        // when the model itself is unpriced or omitted from estimation.
        if amount > 0.0 || result.estimated_cost_usd.is_some() {
            result.estimated_cost_usd = Some(result.estimated_cost_usd.unwrap_or(0.0) + amount);
        }
    }
    if result.reported_cost_usd.is_some() || result.estimated_cost_usd.is_some() {
        result.cost_source = Some(
            if result.reported_cost_usd.is_some() && result.estimated_cost_usd.is_some() {
                "mixed-accounted"
            } else if result.reported_cost_usd.is_some() {
                "provider-reported"
            } else {
                "local-estimate"
            }
            .into(),
        );
    }
    // Keep both the model's applied buckets and request-time web price snapshot.
    // The total represents known components; `WebCost.unknown` records limits.
    let model_snapshot = result.pricing_snapshot.take();
    result.pricing_snapshot = Some(json!({"model":model_snapshot,"web":web.pricing_snapshot,
        "complete":!web.unknown,"knownWebCostUsd":web.reported_cost_usd.or(web.estimated_cost_usd)}));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(pricing: Value) -> Model {
        Model {
            provider_id: "openai".into(),
            id: "gpt-6.1-sol".into(),
            name: "Sol".into(),
            context_length: Some(1050000),
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec![],
            reasoning: None,
            responses_compatible: Some(true),
            fetched_at: "2026-09-30".into(),
            metadata: json!({"pricing":pricing,
                "provenance":{"kind":"openai-documentation","verifiedAt":"2026-09-30"}}),
        }
    }

    #[test]
    fn catalogue_rules_with_unresolved_conditions_do_not_produce_estimates() {
        let done = Completion {
            prompt_tokens: Some(100),
            completion_tokens: Some(10),
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            ..Default::default()
        };
        for pricing in [
            json!({"prompt":"0.01", "completion":"0.01", "request":"0.001"}),
            json!({"prompt":"0.01", "completion":"0.01", "image":"0.1"}),
            json!({"prompt":"0.01", "completion":"0.01", "overrides":{}}),
        ] {
            assert!(estimate(&done, &pricing, true).is_none());
        }
        for condition in [json!({"utc_start":900}), json!({"future_condition":true})] {
            let mut rule = condition;
            rule["min_prompt_tokens"] = json!(10);
            rule["prompt"] = json!("0.1");
            rule["completion"] = json!("0.1");
            assert!(estimate(
                &done,
                &json!({"prompt":"0.01", "completion":"0.01", "overrides":[rule]}),
                true
            )
            .is_none());
        }
    }

    fn router_completion(input: i64) -> Completion {
        Completion {
            prompt_tokens: Some(input),
            completion_tokens: Some(10),
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn router_threshold_is_strict_and_reprices_the_entire_prompt() {
        let pricing = json!({"prompt":"0.01", "completion":"0.02",
            "overrides":[{"min_prompt_tokens":100,"prompt":"0.03"}]});
        for (input, expected, overridden) in [(100, 1.2, false), (101, 3.23, true)] {
            let (amount, snapshot) = estimate(&router_completion(input), &pricing, true).unwrap();
            assert!((amount - expected).abs() < 1e-10);
            assert_eq!(snapshot["rates"]["completion"], "0.02");
            assert_eq!(snapshot["longContextApplied"], overridden);
        }
    }

    #[test]
    fn router_overrides_merge_per_field_in_array_order_not_threshold_order() {
        let pricing = json!({"prompt":"0.01", "completion":"0.02",
        "input_cache_read":"0.001", "input_cache_write":"0.04",
        "overrides":[
            {"min_prompt_tokens":100,"prompt":"0.03","completion":"0.05","input_cache_read":"0.002"},
            {"min_prompt_tokens":10,"prompt":"0.06"},
            {"min_prompt_tokens":100,"completion":"0.07"},
            {"min_prompt_tokens":500,"prompt":"9"}
        ]});
        let mut done = router_completion(101);
        done.cached_input_tokens = Some(20);
        done.cache_write_input_tokens = Some(10);
        let (amount, snapshot) = estimate(&done, &pricing, true).unwrap();
        assert!((amount - (71.0 * 0.06 + 20.0 * 0.002 + 10.0 * 0.04 + 10.0 * 0.07)).abs() < 1e-10);
        for (field, expected) in [
            ("prompt", "0.06"),
            ("completion", "0.07"),
            ("input_cache_read", "0.002"),
            ("input_cache_write", "0.04"),
        ] {
            assert_eq!(snapshot["rates"][field], expected);
        }
        assert_eq!(pricing["prompt"], "0.01");
    }

    #[test]
    fn malformed_or_unevaluable_router_rules_stay_unknown() {
        for rule in [
            json!(null),
            json!([]),
            json!({"min_prompt_tokens":null}),
            json!({"min_prompt_tokens":"100"}),
            json!({"min_prompt_tokens":-1}),
            json!({"min_prompt_tokens":1.5}),
            json!({"min_prompt_tokens":1e30}),
            json!({"future_condition":true,"prompt":"0.1"}),
            json!({"utc_start":900,"utc_end":1700,"prompt":"0.1"}),
            json!({"utc_days":["monday"],"prompt":"0.1"}),
            json!({"min_prompt_tokens":0,"prompt":null}),
            json!({"min_prompt_tokens":0,"completion":"NaN"}),
            json!({"min_prompt_tokens":0,"input_cache_read":"-1"}),
            json!({"min_prompt_tokens":0,"request":"0.01"}),
            json!({"min_prompt_tokens":0,"internal_reasoning":"0.01"}),
            json!({"min_prompt_tokens":0,"input_cache_write_1h":"0.01"}),
        ] {
            let pricing = json!({"prompt":"0.01","completion":"0.02","overrides":[rule]});
            assert!(
                estimate(&router_completion(101), &pricing, true).is_none(),
                "{pricing}"
            );
        }
    }

    #[test]
    fn router_missing_rates_are_inherited_only_when_available() {
        for pricing in [
            json!({"prompt":"0.01","overrides":[{"min_prompt_tokens":100,"prompt":"0.02"}]}),
            json!({"completion":"0.01","overrides":[{"min_prompt_tokens":100,"prompt":"0.02"}]}),
        ] {
            assert!(estimate(&router_completion(100), &pricing, true).is_none());
        }
        let pricing =
            json!({"completion":"0.01","overrides":[{"min_prompt_tokens":100,"prompt":"0.02"}]});
        assert!(estimate(&router_completion(101), &pricing, true).is_some());
        let mut done = router_completion(101);
        done.cached_input_tokens = Some(1);
        assert!(estimate(&done, &pricing, true).is_none());
        done.cached_input_tokens = Some(0);
        done.cache_write_input_tokens = Some(1);
        assert!(estimate(&done, &pricing, true).is_none());
        done.cached_input_tokens = Some(101);
        assert!(estimate(&done, &json!({"prompt":"0.01","completion":"0.02","input_cache_read":"0.001","input_cache_write":"0.01"}), true).is_none());
    }

    #[test]
    fn router_reported_cost_has_priority_over_rules_fees_and_service_tiers() {
        let mut done = router_completion(101);
        for pricing in [
            json!({"prompt":"0.01","completion":"0.02","overrides":[{"utc_start":900}]}),
            json!({"prompt":"0.01","completion":"0.02","request":"0.01"}),
            json!({"prompt":"0.01","completion":"0.02","internal_reasoning":"0"}),
            json!({"prompt":"0.01","completion":"0.02","input_cache_write_1h":"0"}),
        ] {
            let known = model(pricing);
            done.cost = None;
            assert!(account("openrouter", Some(&known), &done)
                .estimated_cost_usd
                .is_none());
            done.cost = Some(0.0);
            let result = account("openrouter", Some(&known), &done);
            assert_eq!(result.reported_cost_usd, Some(0.0));
            assert_eq!(result.cost_source.as_deref(), Some("provider-reported"));
            assert!(result.estimated_cost_usd.is_none() && result.pricing_snapshot.is_none());
        }
        let known = model(json!({"prompt":"0.01","completion":"0.02"}));
        done.service_tier = Some("priority".into());
        done.cost = None;
        assert!(account("openrouter", Some(&known), &done)
            .estimated_cost_usd
            .is_none());
        done.cost = Some(0.7);
        assert_eq!(
            account("openrouter", Some(&known), &done).reported_cost_usd,
            Some(0.7)
        );
    }

    #[test]
    fn distinct_input_buckets_and_reasoning_do_not_double_charge() {
        let done = Completion {
            prompt_tokens: Some(1000),
            completion_tokens: Some(100),
            cached_input_tokens: Some(300),
            cache_write_input_tokens: Some(200),
            reasoning_tokens: Some(40),
            total_tokens: Some(1100),
            ..Default::default()
        };
        let (cost, _) = estimate(
            &done,
            &json!({"input":2.0,"cachedInput":0.1,"cacheWrite":2.5,"output":10.0}),
            false,
        )
        .unwrap();
        assert!((cost - 0.00253).abs() < 1e-10);
    }

    #[test]
    fn long_context_reprices_entire_request_and_malformed_buckets_fail() {
        let mut done = Completion {
            prompt_tokens: Some(273000),
            completion_tokens: Some(100),
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            ..Default::default()
        };
        let pricing =
            json!({"input":2,"output":10,"longContext":{"threshold":272000,"input":4,"output":15}});
        assert!((estimate(&done, &pricing, false).unwrap().0 - 1.0935).abs() < 1e-10);
        done.cached_input_tokens = Some(273001);
        assert!(estimate(&done, &pricing, false).is_none());
    }

    #[test]
    fn reported_cost_wins_and_unknown_pricing_stays_unknown() {
        let mut done = Completion {
            prompt_tokens: Some(100),
            completion_tokens: Some(10),
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            service_tier: Some("default".into()),
            cost: Some(0.7),
            ..Default::default()
        };
        let known = model(json!({"input":2,"output":10}));
        let reported = account("openrouter", Some(&known), &done);
        assert_eq!(reported.reported_cost_usd, Some(0.7));
        assert!(reported.estimated_cost_usd.is_none());
        done.cost = None;
        assert!(account("openai", None, &done).cost_source.is_none());
        assert!(account("openai", Some(&model(json!({}))), &done)
            .cost_source
            .is_none());
        done.service_tier = Some("priority".into());
        assert!(account("openai", Some(&known), &done).cost_source.is_none());
    }

    #[test]
    fn cache_rates_are_substitutes_for_ordinary_input_rate() {
        let pricing = json!({"input":2,"cachedInput":0.1,"cacheWrite":2.5,"output":10});
        let mut done = Completion {
            prompt_tokens: Some(100),
            completion_tokens: Some(0),
            cached_input_tokens: Some(100),
            cache_write_input_tokens: Some(0),
            ..Default::default()
        };
        assert_eq!(estimate(&done, &pricing, false).unwrap().0, 0.00001);
        done.cached_input_tokens = Some(0);
        done.cache_write_input_tokens = Some(100);
        assert_eq!(estimate(&done, &pricing, false).unwrap().0, 0.00025);
        done.cache_write_input_tokens = Some(-1);
        assert!(estimate(&done, &pricing, false).is_none());
    }

    fn web_completion(provider: &str, engine: Option<&str>, count: Option<i64>) -> Completion {
        Completion {
            prompt_tokens: Some(1000),
            completion_tokens: Some(100),
            cached_input_tokens: Some(0),
            cache_write_input_tokens: Some(0),
            total_tokens: Some(1100),
            service_tier: Some("default".into()),
            web: crate::web::WebResult {
                enabled: true,
                used: count.is_some_and(|count| count > 0),
                search_calls: count,
                fetch_calls: Some(0),
                cost: crate::web::WebCost {
                    pricing_snapshot: Some(crate::web::pricing_snapshot(provider, engine)),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn actual_search_actions_add_one_fee_and_never_duplicate_content_tokens() {
        let known = model(json!({"input":2,"output":10}));
        for count in [0, 1, 3] {
            let done = web_completion("openai", None, Some(count));
            let web = web_account("openai", Some(&known), &done);
            assert_eq!(web.estimated_cost_usd, Some(count as f64 * 0.01));
            let total = account("openai", Some(&known), &done);
            assert!(
                (total.estimated_cost_usd.unwrap() - (0.003 + count as f64 * 0.01)).abs() < 1e-10
            );
            assert!(!web.unknown);
            let snapshot = total.pricing_snapshot.unwrap();
            assert_eq!(snapshot["web"]["verifiedAt"], "2026-10-04");
            assert_eq!(snapshot["model"]["applied"]["ordinaryInputTokens"], 1000);
        }
        let mut done = web_completion("openai", None, Some(1));
        done.web.fetch_calls = Some(2); // open_page/find_in_page have no extra search fee.
        assert_eq!(
            web_account("openai", Some(&known), &done).estimated_cost_usd,
            Some(0.01)
        );
    }

    #[test]
    fn pricing_snapshot_is_historical_and_unknowns_remain_partial() {
        let known = model(json!({"input":2,"output":10}));
        let mut done = web_completion("openai", None, Some(1));
        done.web.cost.pricing_snapshot.as_mut().unwrap()["searchCallUsd"] = json!(0.02);
        assert_eq!(
            web_account("openai", Some(&known), &done).estimated_cost_usd,
            Some(0.02)
        );
        done.web.cost.pricing_snapshot.as_mut().unwrap()["searchCallUsd"] = Value::Null;
        assert!(web_account("openai", Some(&known), &done).unknown);
        assert_eq!(
            account("openai", Some(&known), &done).estimated_cost_usd,
            Some(0.003)
        );
        done.web.search_calls = None;
        assert!(web_account("openai", Some(&known), &done)
            .estimated_cost_usd
            .is_none());
        done.web.search_calls = Some(1);
        done.web.cost.pricing_snapshot = Some(crate::web::pricing_snapshot("openai", None));
        done.model = Some("gpt-4.1-mini-2025-04-14".into());
        let partial = web_account("openai", Some(&known), &done);
        assert_eq!(partial.estimated_cost_usd, Some(0.01));
        assert!(partial.unknown); // No speculative additional fixed-block charge.
        done.model = None;
        assert!(web_account("openai", None, &done).unknown);
        assert_eq!(
            account("openai", None, &done).estimated_cost_usd,
            Some(0.01)
        );
    }

    #[test]
    fn router_reported_total_includes_web_once_even_with_published_prices() {
        let known = model(json!({"prompt":"0.000002","completion":"0.00001"}));
        let mut done = web_completion("openrouter", Some("exa"), Some(3));
        done.cost = Some(0.07);
        let web = web_account("openrouter", Some(&known), &done);
        let total = account("openrouter", Some(&known), &done);
        assert_eq!(total.reported_cost_usd, Some(0.07));
        assert!(total.estimated_cost_usd.is_none());
        assert!(web.included_in_reported_total && web.unknown);
        assert!(web.estimated_cost_usd.is_none());
        done.web.cost.reported_cost_usd = Some(0.021);
        let web = web_account("openrouter", Some(&known), &done);
        assert_eq!(web.reported_cost_usd, Some(0.021));
        assert!(!web.unknown);
        assert_eq!(
            account("openrouter", Some(&known), &done).reported_cost_usd,
            Some(0.07)
        );
    }

    #[test]
    fn router_fallback_requires_exact_engine_counts_and_preserves_free_fetch() {
        let known = model(json!({"prompt":"0.000002","completion":"0.00001"}));
        for (engine, rate) in [("exa", 0.007), ("parallel", 0.005), ("perplexity", 0.005)] {
            let mut done = web_completion("openrouter", Some(engine), Some(2));
            done.web.fetch_calls = Some(3);
            let web = web_account("openrouter", Some(&known), &done);
            assert_eq!(web.estimated_cost_usd, Some(2.0 * rate));
            assert!(!web.unknown);
            assert!(
                (account("openrouter", Some(&known), &done)
                    .estimated_cost_usd
                    .unwrap()
                    - (0.003 + 2.0 * rate))
                    .abs()
                    < 1e-10
            );
        }
        for engine in ["auto", "native"] {
            let done = web_completion("openrouter", Some(engine), Some(1));
            let web = web_account("openrouter", Some(&known), &done);
            assert!(web.unknown && web.estimated_cost_usd.is_none());
            assert_eq!(
                account("openrouter", Some(&known), &done).estimated_cost_usd,
                Some(0.003)
            );
        }
        let mut done = web_completion("openrouter", Some("exa"), Some(0));
        done.web.fetch_calls = Some(2);
        done.web.used = true;
        assert_eq!(
            web_account("openrouter", Some(&known), &done).estimated_cost_usd,
            Some(0.0)
        );
        done.web.cost.reported_cost_usd = Some(0.005);
        assert!(web_account("openrouter", None, &done).unknown);
        let mut free_fetch_unknown_count = web_completion("openrouter", Some("exa"), Some(1));
        free_fetch_unknown_count.web.fetch_calls = None;
        assert!(!web_account("openrouter", Some(&known), &free_fetch_unknown_count).unknown);
        let unpriced_model = web_completion("openai", None, Some(0));
        assert!(web_account("openai", None, &unpriced_model).unknown);
        assert!(account("openai", None, &unpriced_model)
            .estimated_cost_usd
            .is_none());
    }
}
