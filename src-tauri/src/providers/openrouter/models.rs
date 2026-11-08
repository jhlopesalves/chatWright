//! Provider catalogue mapping and capability metadata; no request/stream state.
use super::{checked, network_error, BASE};
use crate::db::{self, AppResult, Model};
use serde_json::{json, Map, Value};

/// Retain catalogue rates and complete rules, including future conditions. Unknown
/// conditions must remain visible rather than becoming unconditional prices.
fn catalogue_pricing(pricing: &Value) -> Value {
    let mut selected = Map::new();
    if let Some(object) = pricing.as_object() {
        for (key, value) in object {
            // Keep malformed charges visible as unknown. Dropping them could
            // make zero token rates look like a promise of a free request.
            selected.insert(key.clone(), value.clone());
        }
    }
    Value::Object(selected)
}

fn positive_integer(value: &Value) -> Option<i64> {
    value.as_i64().filter(|n| *n > 0)
}

fn nonempty_text(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn date(value: &Value) -> Option<&str> {
    nonempty_text(value).filter(|s| {
        // Preserve month precision when the provider reports a monthly cutoff.
        chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
            || (s.len() == 7
                && chrono::NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d").is_ok())
    })
}

fn reasoning_metadata(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let mut selected = Map::new();
    if let Some(efforts) = object.get("supported_efforts").and_then(Value::as_array) {
        selected.insert(
            "supported_efforts".into(),
            json!(efforts.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
        );
    }
    if let Some(effort) = object.get("default_effort").and_then(nonempty_text) {
        selected.insert("default_effort".into(), json!(effort));
    }
    for key in ["mandatory", "supports_max_tokens", "sampling_requires_none"] {
        if let Some(value) = object.get(key).and_then(Value::as_bool) {
            selected.insert(key.into(), json!(value));
        }
    }
    (!selected.is_empty()).then_some(Value::Object(selected))
}

/// Old cached catalogues can expose web capability without a network refresh.
/// Tool support comes exclusively from provider metadata, never model names.
pub fn annotate_model(model: &mut Model) {
    if !model.metadata.is_object() {
        model.metadata = json!({});
    }
    let tools = model.supported_parameters.iter().any(|p| p == "tools");
    model.metadata["tools"] = json!({"supportsFunctions":if tools {Some(true)}else{None},"capabilitySource":{"kind":"openrouter-api","confidence":"provider-reported","sourceUrl":"https://openrouter.ai/api/v1/models","fetchedAt":model.fetched_at}});
    model.metadata["web"] = json!({"supportsTools":tools,"supportsWebSearch":tools,
        "capabilitySource":{"kind":"openrouter-api","sourceUrl":"https://openrouter.ai/api/v1/models","fetchedAt":model.fetched_at}});
}

pub async fn fetch_models(client: &reqwest::Client, key: &str) -> AppResult<Vec<Model>> {
    let response = client
        .get(format!("{BASE}/models"))
        .bearer_auth(key)
        .send()
        .await
        .map_err(network_error)?;
    let response = checked(response, key).await?;
    let value: Value = response
        .json()
        .await
        .map_err(|_| "OpenRouter returned an invalid model catalogue".to_string())?;
    let models = value["data"]
        .as_array()
        .ok_or("OpenRouter returned no model list")?;
    let time = db::now();
    let result: Vec<Model> = models
        .iter()
        .filter_map(|entry| map_model(entry, &time))
        .collect();
    if result.is_empty() {
        return Err("OpenRouter returned no text models".into());
    }
    Ok(result)
}

pub(super) fn map_model(entry: &Value, time: &str) -> Option<Model> {
    let input = entry
        .pointer("/architecture/input_modalities")?
        .as_array()?;
    let output = entry
        .pointer("/architecture/output_modalities")?
        .as_array()?;
    if !input.iter().any(|x| x == "text") || !output.iter().any(|x| x == "text") {
        return None;
    }
    let reasoning = reasoning_metadata(&entry["reasoning"]);
    let mut model = Model {
        provider_id: "openrouter".into(),
        id: entry["id"].as_str()?.to_string(),
        name: entry["name"].as_str()?.to_string(),
        context_length: positive_integer(&entry["context_length"]),
        prompt_price: entry
            .pointer("/pricing/prompt")
            .and_then(Value::as_str)
            .map(str::to_string),
        completion_price: entry
            .pointer("/pricing/completion")
            .and_then(Value::as_str)
            .map(str::to_string),
        supported_parameters: entry["supported_parameters"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        reasoning: reasoning.clone(),
        responses_compatible: None,
        fetched_at: time.to_string(),
        metadata: json!({
            "catalogueRevision":db::CATALOGUE_REVISION,
            "description":nonempty_text(&entry["description"]),
            "created":entry["created"].as_i64().filter(|n| *n > 0 && chrono::DateTime::from_timestamp(*n, 0).is_some()),
            "knowledgeCutoff":date(&entry["knowledge_cutoff"]),
            "expirationDate":date(&entry["expiration_date"]),
            "canonicalSlug":nonempty_text(&entry["canonical_slug"]),
            "author":entry["id"].as_str().and_then(|id| id.split_once('/')).map(|(author, _)| author),
            "authorSource":"model-id-namespace",
            "inputModalities":input.iter().filter_map(Value::as_str).collect::<Vec<_>>(),
            "outputModalities":output.iter().filter_map(Value::as_str).collect::<Vec<_>>(),
            "supportedParametersKnown":entry["supported_parameters"].is_array(),
            "maxOutputTokens":entry.pointer("/top_provider/max_completion_tokens").and_then(positive_integer),
            "controls":{
                "temperature":if entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "temperature")) {json!({"min":0,"max":2})} else {Value::Null},
                "topP":if entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "top_p")) {json!({"min":0,"max":1})} else {Value::Null},
                "maxOutput":entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "max_tokens" || item == "max_completion_tokens")),
                "reasoningEfforts":reasoning.as_ref().and_then(|value| value.get("supported_efforts")),
                "defaultReasoningEffort":reasoning.as_ref().and_then(|value| value.get("default_effort")),
                "reasoningMandatory":reasoning.as_ref().and_then(|value| value.get("mandatory"))
                ,"samplingRequiresNone":reasoning.as_ref().and_then(|value| value.get("sampling_requires_none"))
            },
            "pricing":catalogue_pricing(&entry["pricing"]),
            "pricingRulesUnknown":entry["pricing"].get("overrides").is_some_and(|rules| !rules.is_array() || rules.as_array().is_some_and(|items| items.iter().any(|rule| !rule.is_object()))),
            "provenance":{"kind":"openrouter-api","confidence":"provider-reported","sourceUrl":"https://openrouter.ai/api/v1/models","fetchedAt":time}
        }),
    };
    annotate_model(&mut model);
    Some(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> Value {
        json!({"id":"example/model","name":"Example", "architecture":{"input_modalities":["text","image"],"output_modalities":["text"]}})
    }

    #[test]
    fn retains_provider_facts_dates_and_complete_pricing_rules() {
        let mut value = entry();
        value["description"] = json!("Provider description, not an application recommendation.");
        value["created"] = json!(1788220800);
        value["knowledge_cutoff"] = json!("2025-06-01");
        value["expiration_date"] = json!("2027-01-01");
        value["canonical_slug"] = json!("example/model-v1");
        value["top_provider"] = json!({"max_completion_tokens":8192});
        value["supported_parameters"] = json!(["tools", "reasoning"]);
        value["pricing"] = json!({"prompt":"0","completion":"0","request":"0.01", "web_search":"0.004", "overrides":[{"utc_start":900,"utc_end":1700,"utc_days":["monday"],"future_condition":"retain me","prompt":"0.0001"}]});
        let model = map_model(&value, "2026-11-08T12:00:00Z").unwrap();
        assert_eq!(model.metadata["catalogueRevision"], db::CATALOGUE_REVISION);
        assert_eq!(model.metadata["description"], value["description"]);
        assert_eq!(model.metadata["created"], value["created"]);
        assert_eq!(model.metadata["knowledgeCutoff"], value["knowledge_cutoff"]);
        assert_eq!(model.metadata["expirationDate"], value["expiration_date"]);
        assert_eq!(model.metadata["outputModalities"], json!(["text"]));
        assert_eq!(model.metadata["author"], "example");
        assert_eq!(model.metadata["authorSource"], "model-id-namespace");
        assert_eq!(model.metadata["pricing"], value["pricing"]);
        assert_eq!(model.metadata["tools"]["supportsFunctions"], true);
        assert_eq!(model.metadata["provenance"]["fetchedAt"], model.fetched_at);
        value["knowledge_cutoff"] = json!("2025-06");
        assert_eq!(
            map_model(&value, "time").unwrap().metadata["knowledgeCutoff"],
            "2025-06"
        );
    }

    #[test]
    fn missing_or_malformed_fields_remain_unknown() {
        let mut value = entry();
        value["context_length"] = json!(-1);
        value["description"] = json!({"not":"text"});
        value["created"] = json!("yesterday");
        value["knowledge_cutoff"] = json!("2025-99-99");
        value["expiration_date"] = json!(false);
        value["top_provider"] = json!({"max_completion_tokens":-2});
        value["pricing"] =
            json!({"prompt":"", "completion":"-1", "request":true, "overrides":[null]});
        value["reasoning"] = json!({"supported_efforts":"high", "mandatory":"yes"});
        let model = map_model(&value, "cached").unwrap();
        assert_eq!(model.metadata["catalogueRevision"], db::CATALOGUE_REVISION);
        assert!(model.context_length.is_none());
        for key in [
            "description",
            "created",
            "knowledgeCutoff",
            "expirationDate",
            "maxOutputTokens",
        ] {
            assert!(model.metadata[key].is_null(), "{key}");
        }
        assert_eq!(model.metadata["pricing"], value["pricing"]);
        assert_eq!(model.metadata["pricingRulesUnknown"], true);
        assert!(model.reasoning.is_none());
        assert!(model.metadata["tools"]["supportsFunctions"].is_null());
        assert_eq!(model.metadata["supportedParametersKnown"], false);
    }

    #[test]
    fn non_text_models_are_excluded_and_legacy_cache_annotation_preserves_metadata() {
        let mut value = entry();
        value["architecture"]["output_modalities"] = json!(["image"]);
        assert!(map_model(&value, "time").is_none());
        value["architecture"]["output_modalities"] = json!(["text"]);
        let mut model = map_model(&value, "cached").unwrap();
        model.metadata = json!({"inputModalities":["text"], "description":"cached description", "pricing":{"prompt":"0"}});
        annotate_model(&mut model);
        assert!(model.metadata.get("catalogueRevision").is_none());
        assert_eq!(model.metadata["description"], "cached description");
        assert_eq!(model.metadata["pricing"]["prompt"], "0");
        assert!(model.metadata["tools"]["supportsFunctions"].is_null());
    }
}
