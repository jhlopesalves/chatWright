//! Provider catalogue mapping and capability metadata; no request/stream state.
use super::{checked, network_error, BASE};
use crate::db::{self, AppResult, Model};
use serde_json::{json, Map, Value};

fn text_pricing(pricing: &Value) -> Value {
    let mut selected = Map::new();
    for key in [
        "prompt",
        "completion",
        "input_cache_read",
        "input_cache_write",
        "internal_reasoning",
        "input_cache_write_1h",
    ] {
        if let Some(value) = pricing.get(key) {
            selected.insert(key.into(), value.clone());
        }
    }
    if let Some(overrides) = pricing["overrides"].as_array() {
        selected.insert(
            "overrides".into(),
            json!(overrides
                .iter()
                .map(|rule| {
                    let mut item = Map::new();
                    for key in [
                        "min_prompt_tokens",
                        "prompt",
                        "completion",
                        "input_cache_read",
                        "input_cache_write",
                    ] {
                        if let Some(value) = rule.get(key) {
                            item.insert(key.into(), value.clone());
                        }
                    }
                    item
                })
                .collect::<Vec<_>>()),
        );
    }
    Value::Object(selected)
}

/// Old cached catalogues can expose web capability without a network refresh.
/// Tool support comes exclusively from provider metadata, never model names.
pub fn annotate_model(model: &mut Model) {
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
    let mut model = Model {
        provider_id: "openrouter".into(),
        id: entry["id"].as_str()?.to_string(),
        name: entry["name"].as_str()?.to_string(),
        context_length: entry["context_length"].as_i64(),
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
        reasoning: entry
            .get("reasoning")
            .filter(|value| value.is_object())
            .cloned(),
        responses_compatible: None,
        fetched_at: time.to_string(),
        metadata: json!({
            "inputModalities":input,
            "maxOutputTokens":entry.pointer("/top_provider/max_completion_tokens"),
            "controls":{
                "temperature":if entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "temperature")) {json!({"min":0,"max":2})} else {Value::Null},
                "topP":if entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "top_p")) {json!({"min":0,"max":1})} else {Value::Null},
                "maxOutput":entry["supported_parameters"].as_array().is_some_and(|items| items.iter().any(|item| item == "max_tokens" || item == "max_completion_tokens")),
                "reasoningEfforts":entry.pointer("/reasoning/supported_efforts"),
                "defaultReasoningEffort":entry.pointer("/reasoning/default_effort"),
                "reasoningMandatory":entry.pointer("/reasoning/mandatory")
                ,"samplingRequiresNone":entry.pointer("/reasoning/sampling_requires_none")
            },
            "pricing":text_pricing(&entry["pricing"]),
            "provenance":{"kind":"openrouter-api","confidence":"provider-reported","sourceUrl":"https://openrouter.ai/api/v1/models","fetchedAt":time}
        }),
    };
    annotate_model(&mut model);
    Some(model)
}
