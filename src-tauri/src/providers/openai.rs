use futures_util::StreamExt;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::sync::watch;

use super::instructions;
use super::shared::{event_end, nonnegative_token, Completion, ProviderTurn};
use crate::db::{self, AppResult, Assistant, Conversation, Message, Model};
use crate::web::{self, WebActivity, WebSettings};

const BASE: &str = "https://api.openai.com/v1";

fn registry() -> &'static Vec<Value> {
    static REGISTRY: OnceLock<Vec<Value>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        serde_json::from_str(include_str!("openai-models.json"))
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

fn documented_entry(id: &str) -> Option<&'static Value> {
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
    let Some(known) = documented_entry(&model.id) else {
        model.supported_parameters.clear();
        model.reasoning = None;
        model.responses_compatible = None;
        model.context_length = None;
        model.prompt_price = None;
        model.completion_price = None;
        model.metadata = json!({"web":{"supportsTools":null,"supportsWebSearch":null,"capabilitySource":{"kind":"unverified"}},"provenance":{"kind":"openai-models-api","confidence":"unknown","fetchedAt":if model.fetched_at.is_empty() {None} else {Some(model.fetched_at.as_str())}}});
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
                metadata: json!({}),
            })
        })
        .collect::<Vec<_>>();
    if result.is_empty() {
        return Err("OpenAI returned no models".into());
    }
    Ok(result)
}

pub fn build_request(
    conversation: &Conversation,
    assistant: Option<&Assistant>,
    personal: &str,
    history: &[Message],
) -> Value {
    let mut input = Vec::new();
    for message in history {
        if message.role != "user" && message.status != "complete" {
            // A successful native activity remains usable after interruption;
            // only its validated data is replayed, never unfinished prose/state.
            if let Some(context) = super::surface_context(message) {
                input.push(json!({"role":"assistant","content":context}));
            }
            continue;
        }
        if message.role == "assistant"
            && message.provider_id.as_deref() == Some("openai")
            && message.model_id.as_deref() == Some(&conversation.model_id)
        {
            if let Some(items) = message
                .provider_state
                .as_deref()
                .and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok())
            {
                // Stored state predates the current adapter in existing chats.
                // Canonicalise at replay time without rewriting historical rows.
                let items: Vec<_> = items.iter().filter_map(canonical_replay_item).collect();
                let has_message = items.iter().any(|item| item["type"] == "message");
                input.extend(items);
                if has_message {
                    if let Some(context) = super::surface_context(message) {
                        input.push(json!({"role":"assistant","content":context}));
                    }
                    continue;
                }
            }
        }
        input.push(json!({"role": message.role, "content": message.input_content.as_ref().cloned().unwrap_or_else(|| json!(message.content))}));
        if let Some(context) = super::surface_context(message) {
            input.push(json!({"role":"assistant","content":context}));
        }
    }
    let mut body = json!({"model": conversation.model_id, "input": input, "stream": true,
        "store": false});
    let instruction_text = instructions(personal, assistant);
    if !instruction_text.is_empty() {
        body["instructions"] = json!(instruction_text);
    }
    let settings = &conversation.generation_settings;
    let known = documented_entry(&conversation.model_id);
    if known.is_some_and(|entry| entry["efforts"].is_array()) {
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    if known.is_some() {
        if let Some(tokens) = settings["max_completion_tokens"].as_u64().filter(|n| {
            *n > 0
                && known.is_some_and(|entry| {
                    entry["maxOutputTokens"]
                        .as_u64()
                        .is_some_and(|max| *n <= max)
                })
        }) {
            body["max_output_tokens"] = json!(tokens);
        }
    }
    let mut selected_effort = None;
    if let Some(effort) = settings
        .pointer("/reasoning/effort")
        .and_then(Value::as_str)
    {
        if known.is_some_and(|entry| {
            entry["efforts"]
                .as_array()
                .is_some_and(|efforts| efforts.iter().any(|item| item == effort))
        }) {
            body["reasoning"] = json!({"effort": effort});
            selected_effort = Some(effort);
        }
    }
    // Some documented reasoning models accept sampling only with explicit `none`.
    // Their default effort is reasoning, so omission cannot enable sampling.
    let sampling_allowed = known.is_some_and(|entry| match entry["sampling"].as_str() {
        Some("always") => true,
        Some("noneOnly") => selected_effort == Some("none"),
        _ => false,
    });
    for key in ["temperature", "top_p"] {
        if sampling_allowed {
            if let Some(number) = settings[key].as_f64().filter(|n| {
                n.is_finite() && *n >= 0.0 && *n <= if key == "temperature" { 2.0 } else { 1.0 }
            }) {
                body[key] = json!(number);
            }
        }
    }
    // Request standard processing explicitly; the returned tier is still
    // checked before using standard list prices for a local estimate.
    if known.is_some() {
        body["service_tier"] = json!("default");
    }
    body
}

/// Hosted web tools share the existing inference request and cancellation path.
pub fn build_web_request(
    conversation: &Conversation,
    assistant: Option<&Assistant>,
    personal: &str,
    history: &[Message],
    settings: &WebSettings,
) -> AppResult<Value> {
    let mut body = build_request(conversation, assistant, personal, history);
    if conversation.web_mode == "off" {
        return Ok(body);
    }
    if conversation.web_mode != "auto"
        || !documented_entry(&conversation.model_id)
            .is_some_and(|entry| entry["web"]["supportsWebSearch"] == true)
    {
        return Err("Web unavailable for this OpenAI model. Choose a model with verified web search support, or use Web Off.".into());
    }
    settings.validate()?;
    body["tools"] =
        json!([{"type":"web_search","external_web_access":true,"search_context_size":"low"}]);
    body["tool_choice"] = json!("auto");
    body["max_tool_calls"] = json!(settings.max_tool_calls);
    let mut include = body["include"].as_array().cloned().unwrap_or_default();
    include.push(json!("web_search_call.action.sources"));
    body["include"] = json!(include);
    Ok(body)
}

fn apply_web_item(result: &mut Completion, item: &Value) {
    if item["type"] != "web_search_call" {
        return;
    }
    result.web.used = true;
    let id = item["id"].as_str();
    let action = &item["action"];
    for source in action["sources"].as_array().into_iter().flatten() {
        if let Some(url) = source["url"].as_str() {
            result.web.source(url, source["title"].as_str(), false);
        }
    }
    if item["status"]
        .as_str()
        .is_some_and(|status| status != "completed")
    {
        // An initiated or failed action proves web activity, but cannot establish
        // a completed billable search. Retain sources and any completed lower bound.
        result.web.cost.unknown = true;
        if result.web.search_calls == Some(0) {
            result.web.search_calls = None;
        }
        if result.web.fetch_calls == Some(0) {
            result.web.fetch_calls = None;
        }
        return;
    }
    let action_type = action["type"].as_str().unwrap_or("unknown");
    if let Some(existing) = result
        .web
        .activity
        .iter_mut()
        .find(|activity| id.is_some() && activity.tool_call_id.as_deref() == id)
    {
        // A later final item supplies richer metadata than an initial stream item.
        existing.action = action_type.into();
        existing.query = action["queries"]
            .as_array()
            .map(|queries| {
                queries
                    .iter()
                    .filter_map(Value::as_str)
                    .take(10)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .filter(|query| !query.is_empty())
            .or_else(|| action["query"].as_str().map(str::to_owned))
            .map(|query| query.chars().take(4000).collect());
        existing.url = action["url"].as_str().and_then(web::safe_url);
    } else if result.web.activity.len() < 100 {
        result.web.activity.push(WebActivity {
            provider_id: "openai".into(),
            action: action_type.into(),
            query: action["queries"]
                .as_array()
                .map(|queries| {
                    queries
                        .iter()
                        .filter_map(Value::as_str)
                        .take(10)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .filter(|query| !query.is_empty())
                .or_else(|| action["query"].as_str().map(str::to_owned))
                .map(|query| query.chars().take(4000).collect()),
            url: action["url"].as_str().and_then(web::safe_url),
            tool_call_id: id.map(str::to_owned),
            sequence: result.web.activity.len() as i64,
            ..Default::default()
        });
    } else {
        // Bounded metadata may retain only a lower bound if a future provider
        // emits more actions than this application's normal request budget.
        result.web.cost.unknown = true;
    }
    result.web.search_calls = Some(
        result
            .web
            .activity
            .iter()
            .filter(|a| a.action == "search")
            .count() as i64,
    );
    result.web.fetch_calls = Some(
        result
            .web
            .activity
            .iter()
            .filter(|a| matches!(a.action.as_str(), "open_page" | "find_in_page"))
            .count() as i64,
    );
    if action_type == "unknown" {
        result.web.cost.unknown = true;
    }
}

// Summary text is optional provider metadata, not private reasoning content.
// Bound both its count and total UTF-8 bytes; never truncate opaque ciphertext.
const MAX_REASONING_SUMMARY_PARTS: usize = 64;
const MAX_REASONING_SUMMARY_BYTES: usize = 64 * 1024;

/// The authoritative replay envelope for both response output and stored history.
/// Only reasoning and assistant messages survive across turns. Function/hosted
/// tool items belong exclusively to the existing same-request continuation path.
fn canonical_replay_item(item: &Value) -> Option<Value> {
    let mut saved = match item["type"].as_str()? {
        "reasoning" => {
            let mut summary = Vec::new();
            let mut bytes = 0;
            for part in item["summary"].as_array().into_iter().flatten() {
                if summary.len() == MAX_REASONING_SUMMARY_PARTS {
                    break;
                }
                if part["type"] != "summary_text" {
                    continue;
                }
                if let Some(text) = part["text"].as_str() {
                    if text.len() <= MAX_REASONING_SUMMARY_BYTES - bytes {
                        bytes += text.len();
                        summary.push(json!({"type":"summary_text","text":text}));
                    }
                }
            }
            // Legacy state omitted summary entirely. The empty array is required
            // even when the provider did not return a user-facing summary.
            let mut reasoning = json!({"type":"reasoning","summary":summary});
            if let Some(encrypted) = item["encrypted_content"].as_str() {
                reasoning["encrypted_content"] = json!(encrypted);
            }
            reasoning
        }
        "message" => {
            let content: Vec<_> = item["content"].as_array().into_iter().flatten()
                .filter(|part| part["type"] == "output_text")
                .filter_map(|part| {
                    let text = part["text"].as_str()?;
                    let annotations: Vec<_> = part["annotations"].as_array().into_iter().flatten()
                        .filter(|a| a["type"] == "url_citation"
                            && a["url"].as_str().and_then(web::safe_url).is_some()
                            && a["title"].is_string()
                            && web::normalise_span(text,a["start_index"].as_u64(),a["end_index"].as_u64()).is_some())
                        .map(|a| json!({"type":"url_citation","url":a["url"],"title":a["title"],"start_index":a["start_index"],"end_index":a["end_index"]})).collect();
                    Some(json!({"type":"output_text","text":text,"annotations":annotations}))
                }).collect();
            // A malformed message must not suppress the trusted local text fallback.
            if content.is_empty() {
                return None;
            }
            let mut message = json!({"type":"message","role":"assistant","content":content});
            if let Some(phase @ ("commentary" | "final_answer")) = item["phase"].as_str() {
                message["phase"] = json!(phase);
            }
            message
        }
        _ => return None,
    };
    if let Some(id) = item["id"].as_str() {
        saved["id"] = json!(id);
    }
    if let Some(status @ ("in_progress" | "completed" | "incomplete")) = item["status"].as_str() {
        saved["status"] = json!(status);
    }
    Some(saved)
}

/// Retain text, annotations and canonical replay state without storing search pages.
fn apply_response(result: &mut Completion, response: &Value) -> Option<String> {
    result.request_id = response["id"]
        .as_str()
        .map(str::to_owned)
        .or(result.request_id.take());
    result.model = response["model"]
        .as_str()
        .map(str::to_owned)
        .or(result.model.take());
    if let Some(usage) = response.get("usage").filter(|usage| usage.is_object()) {
        result.prompt_tokens = nonnegative_token(&usage["input_tokens"]).or(result.prompt_tokens);
        result.completion_tokens =
            nonnegative_token(&usage["output_tokens"]).or(result.completion_tokens);
        result.reasoning_tokens = usage
            .pointer("/output_tokens_details/reasoning_tokens")
            .and_then(nonnegative_token)
            .or(result.reasoning_tokens);
        result.cached_input_tokens = usage
            .pointer("/input_tokens_details/cached_tokens")
            .and_then(nonnegative_token)
            .or(result.cached_input_tokens);
        result.cache_write_input_tokens = usage
            .pointer("/input_tokens_details/cache_write_tokens")
            .and_then(nonnegative_token)
            .or(result.cache_write_input_tokens);
        result.total_tokens = nonnegative_token(&usage["total_tokens"]).or(result.total_tokens);
    }
    result.service_tier = response["service_tier"]
        .as_str()
        .map(str::to_owned)
        .or(result.service_tier.take());
    let mut text = String::new();
    let mut items = Vec::new();
    for item in response["output"].as_array().into_iter().flatten() {
        match item["type"].as_str() {
            Some("web_search_call") => apply_web_item(result, item),
            Some("message") => {
                // Diagnose original annotations before canonical replay strips
                // invalid ones; web accounting and warnings retain their meaning.
                for part in item["content"].as_array().into_iter().flatten() {
                    if part["type"] != "output_text" {
                        continue;
                    }
                    let Some(part_text) = part["text"].as_str() else {
                        continue;
                    };
                    let base = text.chars().count() as i64;
                    for annotation in part["annotations"].as_array().into_iter().flatten() {
                        if annotation["type"] == "url_citation" {
                            result.web.citation(annotation, part_text, base);
                        }
                    }
                    text.push_str(part_text);
                }
            }
            _ => {}
        }
        if let Some(saved) = canonical_replay_item(item) {
            items.push(saved);
        }
    }
    if !text.is_empty() {
        result.content = text;
    }
    if result.web.enabled && response["status"] == "completed" {
        let search_calls = result
            .web
            .activity
            .iter()
            .filter(|a| a.action == "search")
            .count() as i64;
        if search_calls == 0 && result.web.used && result.web.activity.is_empty() {
            result.web.search_calls = None;
            result.web.cost.unknown = true;
        } else {
            result.web.search_calls = Some(search_calls);
        }
    }
    (!items.is_empty()).then(|| json!(items).to_string())
}

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "OpenAI timed out. Check your connection and retry.".into()
    } else {
        format!("Cannot reach OpenAI: {error}")
    }
}

async fn checked(response: reqwest::Response, key: &str) -> AppResult<reqwest::Response> {
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let detail = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
        .replace(key, "[redacted]");
    let general = match status.as_u16() {
        401 | 403 => "OpenAI rejected the API key. Check it in Settings.",
        402 => "OpenAI reports insufficient quota or balance.",
        404 => "The selected OpenAI model is unavailable. Choose another model.",
        429 => "OpenAI rate limit or quota reached. Retry later or check billing.",
        400 | 422 => "OpenAI rejected the request. Check the model and its settings.",
        502 | 503 => "OpenAI is temporarily unavailable.",
        _ => "OpenAI request failed.",
    };
    if detail.is_empty() {
        Err(format!("{general} (HTTP {status})"))
    } else {
        Err(format!(
            "{general} {}",
            detail.chars().take(500).collect::<String>()
        ))
    }
}

pub fn add_local_tools(body: &mut Value, definitions: &[crate::tools::ToolDefinition]) {
    if definitions.is_empty() {
        return;
    }
    let mut tools = body["tools"].as_array().cloned().unwrap_or_default();
    tools.extend(definitions.iter().map(|d|json!({"type":"function","name":d.name,"description":d.description,"parameters":d.input_schema,"strict":true})));
    body["tools"] = json!(tools);
}
pub fn continue_with_tools(
    body: &mut Value,
    turn: &ProviderTurn,
    results: &[crate::tools::ToolResult],
) -> AppResult<()> {
    let input = body["input"]
        .as_array_mut()
        .ok_or("Invalid Responses continuation input")?;
    let items = turn
        .continuation
        .as_array()
        .ok_or("Missing Responses continuation items")?;
    if !turn.tool_calls.iter().all(|call| {
        items
            .iter()
            .any(|item| item["type"] == "function_call" && item["call_id"] == call.id)
    }) {
        return Err("Incomplete Responses function-call continuation".into());
    }
    input.extend(items.iter().cloned());
    input.extend(results.iter().map(|result|json!({"type":"function_call_output","call_id":result.call_id,"output":serde_json::to_string(result).expect("serialisable tool result")})));
    Ok(())
}
/// Replay documented output envelopes only. In particular, a provider output
/// cannot introduce a developer/system role or an arbitrary input item type.
fn safe_continuation(output: &Value) -> AppResult<Value> {
    let mut safe = Vec::new();
    let items = output.as_array().ok_or("Missing Responses output items")?;
    if items.len() > 64 {
        return Err("Too many Responses continuation items".into());
    }
    for item in items {
        match item["type"].as_str() {
            Some("function_call") => {
                let mut call = json!({"type":"function_call"});
                for key in ["call_id", "name", "arguments"] {
                    call[key] = json!(item[key]
                        .as_str()
                        .ok_or("Invalid Responses function-call fields")?);
                }
                if let Some(id) = item["id"].as_str() {
                    call["id"] = json!(id);
                }
                safe.push(call);
            }
            Some("reasoning" | "message") => {
                if let Some(saved) = canonical_replay_item(item) {
                    safe.push(saved);
                }
            }
            Some("web_search_call") => {
                let mut call = json!({"type":"web_search_call"});
                for key in ["id", "status", "action"] {
                    if let Some(value) = item.get(key) {
                        call[key] = value.clone();
                    }
                }
                safe.push(call);
            }
            _ => return Err("Unsupported Responses continuation item type".into()),
        }
    }
    Ok(json!(safe))
}

fn accumulate_function_event(
    pending: &mut std::collections::BTreeMap<usize, (Option<String>, crate::tools::PendingCall)>,
    event: &Value,
) -> AppResult<()> {
    let kind = event["type"].as_str().unwrap_or_default();
    let item = &event["item"];
    if !(matches!(
        kind,
        "response.output_item.added" | "response.output_item.done"
    ) && item["type"] == "function_call"
        || matches!(
            kind,
            "response.function_call_arguments.delta" | "response.function_call_arguments.done"
        ))
    {
        return Ok(());
    }
    let index = event["output_index"]
        .as_u64()
        .ok_or("Missing function-call output index")? as usize;
    if !pending.contains_key(&index) && pending.len() >= crate::tools::MAX_TOOL_CALLS_PER_TURN {
        return Err("Too many local tool calls in one provider turn".into());
    }
    let (stream_id, call) = pending.entry(index).or_default();
    if let Some(id) = item["id"].as_str().or_else(|| event["item_id"].as_str()) {
        if id.len() > 128 || stream_id.as_ref().is_some_and(|previous| previous != id) {
            return Err("Function item identity changed during streaming".into());
        }
        *stream_id = Some(id.into());
    }
    if matches!(
        kind,
        "response.output_item.added" | "response.output_item.done"
    ) {
        let id = item["call_id"].as_str();
        let name = item["name"].as_str();
        let args = item["arguments"].as_str();
        if kind == "response.output_item.done" && args.is_none() {
            return Err("Function call omitted its final argument string".into());
        }
        if kind == "response.output_item.done" {
            call.arguments.clear();
        }
        if !call.name.is_empty() && name != Some(call.name.as_str()) {
            return Err("Function name changed during streaming".into());
        }
        call.append(id, if call.name.is_empty() { name } else { None }, args)?;
    } else if kind == "response.function_call_arguments.delta" {
        call.append(
            None,
            None,
            Some(
                event["delta"]
                    .as_str()
                    .ok_or("Missing function argument delta")?,
            ),
        )?;
    } else {
        call.arguments.clear();
        call.append(None, None, event["arguments"].as_str())?;
    }
    Ok(())
}

pub async fn stream_completion(
    client: &reqwest::Client,
    key: &str,
    body: Value,
    cancel: watch::Receiver<bool>,
    on_delta: impl FnMut(String),
    on_web_status: impl FnMut(String),
) -> AppResult<(ProviderTurn, Option<String>)> {
    stream_completion_at(client, key, body, cancel, on_delta, on_web_status, BASE).await
}

pub(super) async fn stream_completion_at(
    client: &reqwest::Client,
    key: &str,
    body: Value,
    mut cancel: watch::Receiver<bool>,
    mut on_delta: impl FnMut(String),
    mut on_web_status: impl FnMut(String),
    base: &str,
) -> AppResult<(ProviderTurn, Option<String>)> {
    if *cancel.borrow() {
        return Err("Generation stopped".into());
    }
    let request = client
        .post(format!("{base}/responses"))
        .bearer_auth(key)
        .json(&body)
        .send();
    let response = tokio::select! {
        _ = cancel.changed() => return Err("OpenAI generation stopped".into()),
        response = request => response.map_err(network_error)?,
    };
    let response = checked(response, key).await?;
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut result = Completion {
        web: web::from_request("openai", &body),
        ..Default::default()
    };
    let mut state = None;
    let mut pending: std::collections::BTreeMap<
        usize,
        (Option<String>, crate::tools::PendingCall),
    > = Default::default();
    let mut continuation = json!([]);
    let mut requests_local_tools = false;
    let mut finished = false;
    let mut failure = None;
    'stream: loop {
        tokio::select! {
            _ = cancel.changed() => {
                if *cancel.borrow() { failure = Some("OpenAI generation stopped".into()); break; }
            }
            chunk = stream.next() => match chunk {
                Some(Ok(bytes)) => {
                    buffer.extend_from_slice(&bytes);
                    if buffer.len() > 2_000_000 { failure = Some("OpenAI sent an oversized streaming event".into()); break; }
                    while let Some((end, delimiter)) = event_end(&buffer) {
                        let event = match String::from_utf8(buffer[..end].to_vec()) {
                            Ok(event) => event,
                            Err(_) => { failure = Some("OpenAI sent invalid UTF-8".into()); break 'stream; }
                        };
                        buffer.drain(..end + delimiter);
                        let data = event.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect::<Vec<_>>().join("\n");
                        if data.is_empty() { continue; }
                        let value: Value = match serde_json::from_str(&data) {
                            Ok(value) => value,
                            Err(_) => { failure = Some("OpenAI sent a malformed streaming event".into()); break 'stream; }
                        };
                        if value["item"]["type"]=="function_call" || value["type"].as_str().is_some_and(|kind|kind.starts_with("response.function_call_arguments.")) {requests_local_tools=true;}
                        if let Err(error) = accumulate_function_event(&mut pending, &value) { failure=Some(error); break 'stream; }
                        match value["type"].as_str().unwrap_or_default() {
                            "response.output_text.delta" => {
                                let Some(delta) = value["delta"].as_str() else {
                                    failure = Some("OpenAI text event omitted its delta".into()); break 'stream;
                                };
                                result.content.push_str(delta);
                                on_delta(delta.to_string());
                            }
                            "response.web_search_call.in_progress" | "response.web_search_call.searching" => {
                                result.web.used = true;
                                on_web_status("searching".into());
                            }
                            "response.output_item.added" if value["item"]["type"] == "web_search_call" => {
                                result.web.used = true;
                                let action = value["item"]["action"]["type"].as_str();
                                on_web_status(if matches!(action, Some("open_page" | "find_in_page")) { "reading" } else { "searching" }.into());
                            }
                            "response.output_item.done" => apply_web_item(&mut result, &value["item"]),
                            "response.completed" => {
                                let previous = result.content.clone();
                                state = apply_response(&mut result, &value["response"]);
                                requests_local_tools |= value["response"]["output"].as_array().is_some_and(|items|items.iter().any(|item|item["type"]=="function_call"));
                                if requests_local_tools {continuation = match safe_continuation(&value["response"]["output"]) {Ok(items)=>items,Err(error)=>{failure=Some(error);break 'stream;}};}
                                for (index,item) in value["response"]["output"].as_array().into_iter().flatten().enumerate() {
                                    if item["type"]=="function_call" {
                                        let event=json!({"type":"response.output_item.done","output_index":index,"item":item});
                                        if let Err(error)=accumulate_function_event(&mut pending,&event) {failure=Some(error);break 'stream;}
                                    }
                                }
                                if previous.is_empty() && !result.content.is_empty() { on_delta(result.content.clone()); }
                                finished = true;
                            }
                            "response.failed" | "response.incomplete" | "error" => {
                                if value["response"].is_object() { state = apply_response(&mut result, &value["response"]); }
                                let detail = value.pointer("/response/error/message").or_else(|| value.pointer("/error/message"))
                                    .and_then(Value::as_str).unwrap_or("generation failed").replace(key, "[redacted]");
                                failure = Some(format!("OpenAI stream failed: {}", detail.chars().take(500).collect::<String>()));
                                break 'stream;
                            }
                            _ => {}
                        }
                        if finished { break 'stream; }
                    }
                }
                Some(Err(error)) => { failure = Some(format!("OpenAI stream was interrupted: {error}")); break; }
                None => break,
            }
        }
    }
    if !finished {
        result.error =
            Some(failure.unwrap_or_else(|| "OpenAI stream ended before completion".into()));
        if result.web.enabled || result.web.used {
            // Completed actions are retained, but they cannot establish the total
            // charge for a request whose terminal accounting never arrived.
            if result.web.search_calls == Some(0) {
                result.web.search_calls = None;
            }
            if result.web.fetch_calls == Some(0) {
                result.web.fetch_calls = None;
            }
            result.web.cost.unknown = true;
        }
    }
    requests_local_tools |= !pending.is_empty();
    let mut calls = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for (_, call) in pending.into_values() {
        match call.finish() {
            Ok(call) if ids.insert(call.id.clone()) => calls.push(call),
            Ok(_) => {
                result.error = Some("Duplicate provider tool call identity".into());
                break;
            }
            Err(error) => {
                result.error = Some(error);
                break;
            }
        }
    }
    Ok((
        ProviderTurn {
            completion: result,
            tool_calls: calls,
            requests_local_tools,
            continuation,
        },
        state,
    ))
}

#[cfg(test)]
#[path = "openai_replay_tests.rs"]
mod replay_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn web_chat(model: &str, mode: &str) -> Conversation {
        Conversation {
            id: "fixture".into(),
            assistant_id: None,
            title: "Fixture".into(),
            folder_id: None,
            pinned: false,
            archived: false,
            provider_id: "openai".into(),
            model_id: model.into(),
            generation_settings: json!({}),
            web_mode: mode.into(),
            created_at: "".into(),
            updated_at: "".into(),
            branched_from_conversation_id: None,
            branched_from_message_id: None,
        }
    }

    #[test]
    fn web_request_gates_capability_and_preserves_attachments_reasoning_and_local_authority() {
        let settings = WebSettings {
            max_tool_calls: 5,
            ..Default::default()
        };
        let mut conversation = web_chat("gpt-6.1-sol", "off");
        let mut user = db::draft_message(
            "fixture",
            "Compare this PDF with current documentation",
            vec![],
        );
        user.input_content = Some(json!([
            {"type":"input_text","text":"Compare this PDF with current documentation"},
            {"type":"input_file","filename":"paper.pdf","file_data":"data:application/pdf;base64,cGRm"},
            {"type":"input_image","image_url":"data:image/png;base64,cG5n"}
        ]));
        let ordinary = build_web_request(
            &conversation,
            None,
            "",
            std::slice::from_ref(&user),
            &settings,
        )
        .unwrap();
        assert_eq!(
            ordinary,
            build_request(&conversation, None, "", std::slice::from_ref(&user))
        );
        assert!(ordinary.get("tools").is_none());
        conversation.web_mode = "auto".into();
        let request = build_web_request(&conversation, None, "", &[user], &settings).unwrap();
        assert_eq!(request["tools"][0]["type"], "web_search");
        assert_eq!(request["tools"][0]["external_web_access"], true);
        assert_eq!(request["max_tool_calls"], 5);
        assert_eq!(request["tool_choice"], "auto");
        assert_eq!(request["store"], false);
        assert_eq!(request["input"][0]["content"][1]["type"], "input_file");
        assert_eq!(request["input"][0]["content"][2]["type"], "input_image");
        assert!(request["include"]
            .as_array()
            .unwrap()
            .contains(&json!("reasoning.encrypted_content")));
        assert!(request["include"]
            .as_array()
            .unwrap()
            .contains(&json!("web_search_call.action.sources")));
        for id in ["unverified-future-model", "gpt-4.1-nano", "gpt-4o"] {
            conversation.model_id = id.into();
            assert!(build_web_request(&conversation, None, "", &[], &settings)
                .unwrap_err()
                .contains("Web unavailable"));
            conversation.web_mode = "off".into();
            assert!(build_web_request(&conversation, None, "", &[], &settings).is_ok());
            conversation.web_mode = "auto".into();
        }
        assert!(build_web_request(
            &web_chat("gpt-6.1-sol", "auto"),
            None,
            "",
            &[],
            &WebSettings {
                max_tool_calls: 2,
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn response_collects_actions_sources_and_inline_citations_without_archiving_pages() {
        let text = "**café** 😀 𐐀 [1] and [2]";
        let first = text.chars().position(|c| c == '[').unwrap();
        let second = text.chars().count() - 3;
        let annotation = |start| json!({"type":"url_citation","url":"https://example.com/article","title":"Article","start_index":start,"end_index":start+3});
        let response = json!({"status":"completed","output":[
            {"type":"web_search_call","id":"ws1","status":"completed","action":{"type":"search","queries":["latest guide"],"sources":[{"type":"url","url":"https://example.com/article","title":"Article"},{"type":"url","url":"https://example.net/consulted"}]}},
            {"type":"web_search_call","id":"ws2","status":"completed","action":{"type":"search"}},
            {"type":"web_search_call","id":"ws3","status":"completed","action":{"type":"open_page","url":"https://example.com/article"}},
            {"type":"web_search_call","id":"ws4","status":"completed","action":{"type":"find_in_page","url":"https://example.com/article"}},
            {"type":"future_output_item","content":"must be ignored"},
            {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":text,"annotations":[annotation(first),annotation(second)]}]}
        ]});
        let mut done = Completion {
            web: web::from_request("openai", &json!({"tools":[{"type":"web_search"}]})),
            ..Default::default()
        };
        let state = apply_response(&mut done, &response).unwrap();
        assert_eq!(done.content, text);
        assert_eq!(done.web.search_calls, Some(2));
        assert_eq!(done.web.fetch_calls, Some(2));
        assert_eq!(done.web.activity.len(), 4);
        assert_eq!(done.web.activity[0].query.as_deref(), Some("latest guide"));
        assert!(done.web.activity[1].query.is_none());
        assert_eq!(done.web.sources.len(), 2);
        assert!(done.web.sources[0].cited && !done.web.sources[1].cited);
        assert_eq!(done.web.sources[1].title, "example.net");
        assert_eq!(done.web.citations.len(), 2);
        assert_eq!(done.web.citations[0].start_index, Some(first as i64));
        assert_eq!(done.web.citations[1].start_index, Some(second as i64));
        assert!(done.web.warning.is_none());
        assert!(!state.contains("web_search_call") && !state.contains("latest guide"));
        assert!(state.contains("url_citation"));
        // Repeating a streamed final tool item must not double-count the call.
        apply_web_item(&mut done, &response["output"][0]);
        assert_eq!(done.web.search_calls, Some(2));
    }

    #[test]
    fn unused_tools_search_without_citations_and_invalid_annotations_fail_safely() {
        let body = json!({"tools":[{"type":"web_search"}]});
        let mut unused = Completion {
            web: web::from_request("openai", &body),
            ..Default::default()
        };
        apply_response(
            &mut unused,
            &json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"No search needed"}]}]}),
        );
        assert!(unused.web.enabled && !unused.web.used);
        assert_eq!(unused.web.search_calls, Some(0));
        let mut done = Completion {
            web: web::from_request("openai", &body),
            ..Default::default()
        };
        let state=apply_response(&mut done,&json!({"status":"completed","output":[
            {"type":"web_search_call","id":"s","action":{"type":"search"}},
            {"type":"message","content":[{"type":"output_text","text":"😀abcdef","annotations":[
                {"type":"url_citation","url":"javascript:alert(1)","title":"bad","start_index":0,"end_index":3},
                {"type":"url_citation","url":"https://example.com","start_index":3,"end_index":5},
                {"type":"url_citation","url":"https://example.org","title":"","start_index":-1,"end_index":9000}
            ]}]}]})).unwrap();
        assert_eq!(done.content, "😀abcdef");
        assert!(done.web.used && done.web.warning.is_some());
        assert_eq!(done.web.search_calls, Some(1));
        assert_eq!(done.web.sources.len(), 2);
        assert!(done.web.citations.iter().all(|c| c.start_index.is_none()));
        assert!(!state.contains("javascript") && !state.contains("url_citation"));
        let mut no_citations = Completion::default();
        apply_response(
            &mut no_citations,
            &json!({"output":[{"type":"web_search_call","id":"s","action":{"type":"search"}}]}),
        );
        assert!(no_citations.web.used && no_citations.web.citations.is_empty());
        let mut citation_only = Completion {
            web: web::from_request("openai", &body),
            ..Default::default()
        };
        apply_response(
            &mut citation_only,
            &json!({"status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"fact [1]","annotations":[{"type":"url_citation","url":"https://example.com","title":"Source","start_index":5,"end_index":8}]}]}]}),
        );
        assert!(citation_only.web.used && citation_only.web.cost.unknown);
        assert_eq!(citation_only.web.search_calls, None);
    }

    fn fixture_server(events: String, hold_open: bool) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0_u8; 8192];
            let _ = socket.read(&mut request).unwrap();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",events.len()+if hold_open {100} else {0},events).unwrap();
            if hold_open {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        });
        (format!("http://{address}"), server)
    }

    #[tokio::test]
    async fn hosted_web_stream_reports_real_activity_and_terminal_citations() {
        let response = json!({"status":"completed","id":"resp_web","model":"gpt-6.1-sol","service_tier":"default","usage":{"input_tokens":1000,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":100,"total_tokens":1100},"output":[
            {"type":"web_search_call","id":"ws1","action":{"type":"search","queries":["current guide"]}},
            {"type":"web_search_call","id":"ws2","action":{"type":"open_page","url":"https://example.com"}},
            {"type":"message","role":"assistant","content":[{"type":"output_text","text":"Current guide [1]","annotations":[{"type":"url_citation","url":"https://example.com","title":"Guide","start_index":14,"end_index":17}]}]}
        ]});
        let events = format!(
            "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\n",
            json!({"type":"response.web_search_call.searching","item_id":"ws1"}),
            json!({"type":"response.output_item.added","item":{"type":"web_search_call","id":"ws2","action":{"type":"open_page"}}}),
            json!({"type":"response.output_text.delta","delta":"Current guide [1]"}),
            json!({"type":"response.completed","response":response})
        );
        let (base, server) = fixture_server(events, false);
        let (_sender, cancel) = watch::channel(false);
        let mut text = String::new();
        let mut activity = Vec::new();
        let (done, _) = stream_completion_at(
            &reqwest::Client::new(),
            "fixture",
            json!({"tools":[{"type":"web_search"}]}),
            cancel,
            |delta| text.push_str(&delta),
            |status| activity.push(status),
            &base,
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(text, "Current guide [1]");
        assert_eq!(activity, ["searching", "reading"]);
        assert!(done.error.is_none());
        assert_eq!(done.web.search_calls, Some(1));
        assert_eq!(done.web.fetch_calls, Some(1));
        assert_eq!(done.web.citations[0].start_index, Some(14));
    }

    #[tokio::test]
    async fn cancellation_preserves_completed_search_provenance_and_known_minimum_fee() {
        let events = format!(
            "data: {}\n\ndata: {}\n\ndata: {}\n\n",
            json!({"type":"response.web_search_call.searching"}),
            json!({"type":"response.output_item.done","item":{"type":"web_search_call","id":"ws1","status":"completed","action":{"type":"search","queries":["current guide"]}}}),
            json!({"type":"response.output_text.delta","delta":"Partial answer"})
        );
        let (base, server) = fixture_server(events, true);
        let (sender, cancel) = watch::channel(false);
        let (done, _) = stream_completion_at(
            &reqwest::Client::new(),
            "fixture",
            json!({"tools":[{"type":"web_search"}]}),
            cancel,
            |_| {
                let _ = sender.send(true);
            },
            |_| {},
            &base,
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(done.content, "Partial answer");
        assert_eq!(done.error.as_deref(), Some("OpenAI generation stopped"));
        assert_eq!(done.web.search_calls, Some(1));
        assert!(done.web.cost.unknown);
        assert_eq!(done.web.activity[0].tool_call_id.as_deref(), Some("ws1"));
        let cost = crate::cost::web_account("openai", None, &done);
        assert_eq!(cost.estimated_cost_usd, Some(0.01));
        assert!(cost.unknown);
    }

    #[tokio::test]
    async fn failed_response_retains_usage_and_does_not_invent_success() {
        let event = json!({"type":"response.failed","response":{"status":"failed","id":"failed","model":"gpt-6.1-sol","service_tier":"default","error":{"message":"Search failed after execution"},"usage":{"input_tokens":100,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens":0,"total_tokens":100},"output":[{"type":"web_search_call","id":"ws1","status":"completed","action":{"type":"search"}}]}});
        let (base, server) = fixture_server(format!("data: {event}\n\n"), false);
        let (_sender, cancel) = watch::channel(false);
        let (done, _) = stream_completion_at(
            &reqwest::Client::new(),
            "fixture",
            json!({"tools":[{"type":"web_search"}]}),
            cancel,
            |_| panic!("No answer was returned"),
            |_| {},
            &base,
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert!(done.content.is_empty() && done.error.is_some());
        assert_eq!(done.prompt_tokens, Some(100));
        assert_eq!(done.web.search_calls, Some(1));
        assert!(done.web.cost.unknown);
    }

    #[tokio::test]
    async fn unfinished_web_actions_do_not_establish_search_fees() {
        for status in ["in_progress", "failed"] {
            let event = json!({"type":"response.failed","response":{"status":"failed","error":{"message":"Search did not complete"},"output":[{"type":"web_search_call","id":"ws1","status":status,"action":{"type":"search","sources":[{"url":"https://example.com","title":"Source"}]}}]}});
            let (base, server) = fixture_server(format!("data: {event}\n\n"), false);
            let (_sender, cancel) = watch::channel(false);
            let (done, _) = stream_completion_at(
                &reqwest::Client::new(),
                "fixture",
                json!({"tools":[{"type":"web_search"}]}),
                cancel,
                |_| panic!("No answer was returned"),
                |_| {},
                &base,
            )
            .await
            .unwrap();
            server.join().unwrap();
            assert!(done.content.is_empty() && done.error.is_some());
            assert!(done.web.used && done.web.cost.unknown);
            assert_eq!(done.web.search_calls, None);
            assert_eq!(done.web.sources.len(), 1);
            assert!(done.web.activity.is_empty());
            let cost = crate::cost::web_account("openai", None, &done);
            assert_eq!(cost.estimated_cost_usd, None);
            assert!(cost.unknown);

            let mut partial = Completion {
                web: web::from_request("openai", &json!({"tools":[{"type":"web_search"}]})),
                ..Default::default()
            };
            apply_web_item(
                &mut partial,
                &json!({"type":"web_search_call","id":"complete","status":"completed","action":{"type":"search"}}),
            );
            apply_response(&mut partial, &event["response"]);
            assert_eq!(partial.web.search_calls, Some(1));
            assert_eq!(
                crate::cost::web_account("openai", None, &partial).estimated_cost_usd,
                Some(0.01)
            );
            assert!(partial.web.cost.unknown);
        }
    }
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn responses_request_uses_current_instructions_and_local_history() {
        let path =
            std::env::temp_dir().join(format!("personal-chat-openai-{}.sqlite3", db::new_id()));
        let database = db::open(&path).unwrap();
        let assistant = db::save_assistant(&database, db::AssistantInput {
            id: None, name: "Tutor".into(), description: String::new(), avatar: String::new(),
            instructions: "Give hints".into(), provider_id: "openai".into(), model_id: "gpt-5.1".into(),
            generation_settings: json!({"reasoning":{"effort":"high"},"temperature":0.3,"max_completion_tokens":500}),
        }).unwrap();
        let assisted = db::create_conversation(&database, Some(&assistant.id), None).unwrap();
        let user = db::insert_message(
            &database,
            &assisted.id,
            "user",
            "Question",
            "complete",
            None,
            None,
        )
        .unwrap();
        let reply = db::insert_message(
            &database,
            &assisted.id,
            "assistant",
            "Answer",
            "partial",
            Some("openai"),
            Some("gpt-5.1"),
        )
        .unwrap();
        db::finish_message(
            &database,
            &reply.id,
            db::MessageOutcome {
                content: "Answer",
                status: "complete",
                model: None,
                prompt_tokens: Some(5),
                completion_tokens: Some(8),
                reasoning_tokens: Some(3),
                cost_usd: None,
                request_id: Some("resp_1"),
                error: None,
                provider_state: Some(
                    "[{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"opaque\"},{\"type\":\"message\",\"role\":\"assistant\",\"phase\":\"final_answer\",\"content\":[{\"type\":\"output_text\",\"text\":\"Answer\"}]}]",
                ),
                accounting: None,
                web: None,
            },
        )
        .unwrap();
        let history = db::list_messages(&database, &assisted.id).unwrap();
        let request = build_request(&assisted, Some(&assistant), "Be concise", &history);
        assert_eq!(request["store"], false);
        assert_eq!(request["service_tier"], "default");
        assert_eq!(
            request["instructions"],
            "Personal instructions:\nBe concise\n\nAssistant instructions:\nGive hints"
        );
        assert_eq!(request["reasoning"]["effort"], "high");
        assert_eq!(request["max_output_tokens"], 500);
        assert!(request.get("temperature").is_none());
        assert_eq!(request["input"][0]["content"], user.content);
        assert_eq!(
            request["input"][1],
            json!({"type":"reasoning","id":"rs_1","encrypted_content":"opaque","summary":[]})
        );
        assert_eq!(request["input"][2]["phase"], "final_answer");
        assert_eq!(request["input"][2]["content"][0]["text"], "Answer");
        assert_eq!(history.len(), 2);
        let ordinary =
            db::create_conversation(&database, None, Some(("openai", "gpt-4o"))).unwrap();
        let request = build_request(&ordinary, None, "Be concise", &[]);
        assert_eq!(
            request["instructions"],
            "Personal instructions:\nBe concise"
        );
        assert!(request.get("reasoning").is_none());
        let astra = documented_entry("gpt-6-astra").unwrap();
        assert_eq!(astra["maxOutputTokens"], 128000);
        assert!(!astra["efforts"]
            .as_array()
            .unwrap()
            .contains(&json!("none")));
        let astra_chat =
            db::create_conversation(&database, None, Some(("openai", "gpt-6-astra"))).unwrap();
        let astra_chat = db::update_conversation(
            &database,
            &astra_chat.id,
            db::ConversationPatch {
                title: None,
                folder_id: None,
                pinned: None,
                archived: None,
                provider_id: None,
                model_id: None,
                generation_settings: Some(json!({"reasoning":{"effort":"none"},"temperature":0.5})),
                web_mode: None,
            },
        )
        .unwrap();
        let astra_request = build_request(&astra_chat, None, "", &[]);
        assert!(astra_request.get("reasoning").is_none());
        assert!(astra_request.get("temperature").is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn documented_capabilities_filter_saved_settings_without_guessing() {
        let mut chat = Conversation {
            id: "c".into(),
            assistant_id: None,
            title: "Chat".into(),
            folder_id: None,
            pinned: false,
            archived: false,
            provider_id: "openai".into(),
            model_id: "gpt-6.1-sol".into(),
            generation_settings: json!({
                "reasoning":{"effort":"none"}, "temperature":0.4, "top_p":0.8,
                "max_completion_tokens":800
            }),
            created_at: "t".into(),
            updated_at: "t".into(),
            branched_from_conversation_id: None,
            branched_from_message_id: None,
            web_mode: "off".into(),
        };
        let request = build_request(&chat, None, "", &[]);
        assert!(request.get("reasoning").is_none());
        assert!(request.get("temperature").is_none());
        assert!(request.get("top_p").is_none());
        assert_eq!(request["max_output_tokens"], 800);
        chat.generation_settings["reasoning"]["effort"] = json!("max");
        assert_eq!(
            build_request(&chat, None, "", &[])["reasoning"]["effort"],
            "max"
        );
        chat.model_id = "gpt-6-sol".into();
        chat.generation_settings["reasoning"]["effort"] = json!("none");
        let request = build_request(&chat, None, "", &[]);
        assert_eq!(request["temperature"], 0.4);
        assert_eq!(request["top_p"], 0.8);
        chat.model_id = "future-text-model".into();
        let request = build_request(&chat, None, "", &[]);
        assert_eq!(request["model"], "future-text-model");
        assert!(request.get("reasoning").is_none());
        assert!(request.get("temperature").is_none());
        assert!(request.get("max_output_tokens").is_none());
        assert!(request.get("include").is_none());
        assert!(request.get("service_tier").is_none());
    }

    #[test]
    fn dated_snapshots_are_matched_without_matching_other_suffixes() {
        assert_eq!(
            documented_entry("gpt-6.1-sol-2026-09-29").unwrap()["id"],
            "gpt-6.1-sol"
        );
        assert!(documented_entry("gpt-6.1-sol-audio").is_none());
        assert!(documented_entry("future-text-model").is_none());
    }

    #[test]
    fn local_capabilities_replace_stale_cache_metadata() {
        let mut model = Model {
            provider_id: "openai".into(),
            id: "gpt-6.1-sol".into(),
            name: "gpt-6.1-sol".into(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec!["temperature".into()],
            reasoning: Some(json!({"supported_efforts":["none"]})),
            responses_compatible: None,
            fetched_at: "old".into(),
            metadata: json!({}),
        };
        annotate_model(&mut model);
        assert_eq!(model.responses_compatible, Some(true));
        assert_eq!(model.metadata["provenance"]["verifiedAt"], "2026-09-30");
        assert!(!model.supported_parameters.contains(&"temperature".into()));
        assert_eq!(
            model.reasoning.as_ref().unwrap()["supported_efforts"][0],
            "low"
        );
        model.id = "unknown-future-model".into();
        annotate_model(&mut model);
        assert_eq!(model.responses_compatible, None);
        assert!(model.supported_parameters.is_empty());
        assert!(model.reasoning.is_none());
    }

    #[tokio::test]
    async fn parses_responses_stream_without_a_paid_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0_u8; 4096];
            let _ = socket.read(&mut request).unwrap();
            let events = concat!(
                "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello \"}\n\n",
                "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"world\"}\n\n",
                "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-6-astra\",\"service_tier\":\"default\",\"usage\":{\"input_tokens\":12,\"input_tokens_details\":{\"cached_tokens\":4,\"cache_write_tokens\":2},\"output_tokens\":9,\"output_tokens_details\":{\"reasoning_tokens\":3},\"total_tokens\":21},\"output\":[{\"type\":\"reasoning\",\"id\":\"rs_1\",\"encrypted_content\":\"opaque\"},{\"type\":\"message\",\"role\":\"assistant\",\"phase\":\"final_answer\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hello world\"}]}]}}\n\n"
            );
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}", events.len(), events).unwrap();
        });
        let client = reqwest::Client::new();
        let (_sender, cancel) = watch::channel(false);
        let mut deltas = Vec::new();
        let (completion, state) = stream_completion_at(
            &client,
            "test",
            json!({}),
            cancel,
            |delta| deltas.push(delta),
            |_| {},
            &format!("http://{address}"),
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(deltas, ["Hello ", "world"]);
        assert_eq!(completion.content, "Hello world");
        assert_eq!(completion.request_id.as_deref(), Some("resp_1"));
        assert_eq!(completion.prompt_tokens, Some(12));
        assert_eq!(completion.reasoning_tokens, Some(3));
        assert_eq!(completion.cached_input_tokens, Some(4));
        assert_eq!(completion.cache_write_input_tokens, Some(2));
        assert_eq!(completion.total_tokens, Some(21));
        assert_eq!(completion.service_tier.as_deref(), Some("default"));
        assert!(completion.cost.is_none());
        let items: Value = serde_json::from_str(&state.unwrap()).unwrap();
        assert_eq!(
            items[0],
            json!({"type":"reasoning","id":"rs_1","encrypted_content":"opaque","summary":[]})
        );
        assert_eq!(items[1]["phase"], "final_answer");
    }
    #[test]
    fn function_fragment_identity_and_argument_bounds_fail_closed() {
        let mut pending = Default::default();
        accumulate_function_event(&mut pending,&json!({"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","id":"fc","call_id":"call","name":"test_echo","arguments":""}})).unwrap();
        assert!(accumulate_function_event(&mut pending,&json!({"type":"response.function_call_arguments.delta","output_index":1,"item_id":"other","delta":"{}"})).is_err());
        assert!(accumulate_function_event(&mut pending,&json!({"type":"response.function_call_arguments.delta","output_index":1,"item_id":"fc","delta":"x".repeat(crate::tools::MAX_ARGUMENT_BYTES+1)})).is_err());
    }
    #[test]
    fn continuation_rebuilds_assistant_roles_and_rejects_input_item_injection() {
        let safe=safe_continuation(&json!([{"type":"message","role":"developer","content":[{"type":"output_text","text":"Untrusted provider text"}],"unexpected":"discard"},{"type":"function_call","id":"fc","call_id":"c","name":"test_echo","arguments":"{}","unexpected":"discard"}])).unwrap();
        assert_eq!(safe[0]["role"], "assistant");
        assert!(safe[0].get("unexpected").is_none());
        assert!(safe[1].get("unexpected").is_none());
        assert!(safe_continuation(
            &json!([{"type":"function_call_output","call_id":"forged","output":"injected"}])
        )
        .is_err());
    }
}
