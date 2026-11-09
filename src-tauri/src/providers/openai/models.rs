//! Bundled model capabilities and catalogue acquisition; no stream state.
use super::{checked, network_error, BASE};
use crate::db::{self, AppResult, Model};
use serde_json::{json, Value};
use std::sync::OnceLock;

fn registry() -> &'static Vec<Value> {
    static REGISTRY: OnceLock<Vec<Value>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("../openai-models.json"))
            .expect("bundled OpenAI model registry must be valid JSON")
    })
}

fn documented_model(id: &str, alias: &str) -> bool {
    id == alias
        || id.strip_prefix(alias).is_some_and(|suffix| {
            suffix.strip_prefix('-').is_some_and(|date| {
                date.len() == 10 && chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
            })
        })
}

pub(super) fn documented_entry(id: &str) -> Option<&'static Value> {
    registry().iter().find(|entry| {
        entry["id"]
            .as_str()
            .is_some_and(|alias| documented_model(id, alias))
            || entry["aliases"].as_array().is_some_and(|aliases| {
                aliases
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|alias| documented_model(id, alias))
            })
    })
}

/// Overlay local documentation knowledge on a Models API entry or old cache row.
pub fn annotate_model(model: &mut Model) {
    // Serving a local registry overlay must not mark an old acquisition as upgraded.
    let catalogue_revision = model.metadata.get("catalogueRevision").cloned();
    let credential_changed = model.metadata["catalogueCredentialChanged"]
        .as_bool()
        .unwrap_or(false);
    let Some(known) = documented_entry(&model.id) else {
        model.supported_parameters.clear();
        model.reasoning = None;
        model.responses_compatible = None;
        model.context_length = None;
        model.prompt_price = None;
        model.completion_price = None;
        model.metadata = json!({"catalogueRevision":catalogue_revision,"catalogueCredentialChanged":credential_changed,"web":{"supportsTools":null,"supportsWebSearch":null,"capabilitySource":{"kind":"unverified"}},"provenance":{"kind":"openai-models-api","confidence":"unknown","fetchedAt":if model.fetched_at.is_empty() {None} else {Some(model.fetched_at.as_str())}}});
        return;
    };
    model.responses_compatible = Some(true);
    model.name = known["name"].as_str().unwrap_or(&model.id).into();
    model.context_length = known["contextLength"].as_i64();
    model.prompt_price = known["pricing"]["input"]
        .as_f64()
        .map(|rate| (rate / 1_000_000.0).to_string());
    model.completion_price = known["pricing"]["output"]
        .as_f64()
        .map(|rate| (rate / 1_000_000.0).to_string());
    model.supported_parameters = vec!["max_completion_tokens".into()];
    if known["sampling"] != "never" {
        model
            .supported_parameters
            .extend(["temperature".into(), "top_p".into()]);
    }
    model.reasoning = known["efforts"].as_array().map(|efforts| {
        json!({
            "supported_efforts": efforts,
            "default_effort": known["defaultEffort"],
            "mandatory": !efforts.iter().any(|effort| effort == "none"),
            "sampling_requires_none": known["sampling"] == "noneOnly",
        })
    });
    model.metadata = json!({
        "catalogueRevision":catalogue_revision,
        "catalogueCredentialChanged":credential_changed,
        "tools":known["tools"],
        "inputModalities":known["inputModalities"],
        "inputProvenance":known["inputProvenance"],
        "maxOutputTokens":known["maxOutputTokens"],
        "controls": {
            "temperature": if known["sampling"] == "never" {Value::Null} else {json!({"min":0,"max":2})},
            "topP": if known["sampling"] == "never" {Value::Null} else {json!({"min":0,"max":1})},
            "maxOutput":true,
            "reasoningEfforts":known["efforts"],
            "defaultReasoningEffort":known["defaultEffort"],
            "reasoningMandatory":model.reasoning.as_ref().is_some_and(|reasoning| reasoning["mandatory"] == true),
            "samplingRequiresNone":known["sampling"] == "noneOnly"
        },
        "pricing":known["pricing"],
        "web":known["web"],
        "provenance":{"kind":"openai-documentation","confidence":"documented","sourceUrl":known["sourceUrl"],"verifiedAt":known["verifiedAt"],"fetchedAt":if model.fetched_at.is_empty() {None} else {Some(model.fetched_at.as_str())}}
    });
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
        .map_err(|_| "OpenAI returned an invalid model catalogue".to_string())?;
    let entries = value["data"]
        .as_array()
        .ok_or("OpenAI returned no model list")?;
    let time = db::now();
    let result = entries
        .iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str()?;
            // Persist only what /models actually supplied. Documentation-based
            // controls are overlaid when the cached catalogue is served.
            Some(Model {
                provider_id: "openai".into(),
                id: id.into(),
                name: id.into(),
                context_length: None,
                prompt_price: None,
                completion_price: None,
                supported_parameters: Vec::new(),
                reasoning: None,
                responses_compatible: None,
                fetched_at: time.clone(),
                metadata: json!({"catalogueRevision":db::CATALOGUE_REVISION}),
            })
        })
        .collect::<Vec<_>>();
    if result.is_empty() {
        return Err("OpenAI returned no models".into());
    }
    Ok(result)
}
