use futures_util::StreamExt;
use serde_json::{json, Map, Value};
use tokio::sync::watch;

use super::shared::{event_end, nonnegative_token, Completion, ProviderTurn};
use super::{instructions, visible_history};
use crate::db::{self, AppResult, Assistant, Conversation, Message, Model};
use crate::web::{self, WebActivity, WebSettings};

const BASE: &str = "https://openrouter.ai/api/v1";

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

fn apply_usage(result: &mut Completion, usage: &Value) {
    result.prompt_tokens = nonnegative_token(&usage["prompt_tokens"]).or(result.prompt_tokens);
    result.completion_tokens =
        nonnegative_token(&usage["completion_tokens"]).or(result.completion_tokens);
    result.reasoning_tokens = usage
        .pointer("/completion_tokens_details/reasoning_tokens")
        .and_then(nonnegative_token)
        .or_else(|| nonnegative_token(&usage["reasoning_tokens"]))
        .or(result.reasoning_tokens);
    result.cached_input_tokens = usage
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(nonnegative_token)
        .or(result.cached_input_tokens);
    result.cache_write_input_tokens = usage
        .pointer("/prompt_tokens_details/cache_write_tokens")
        .and_then(nonnegative_token)
        .or(result.cache_write_input_tokens);
    result.total_tokens = nonnegative_token(&usage["total_tokens"]).or(result.total_tokens);
    result.cost = usage["cost"]
        .as_f64()
        .filter(|cost| cost.is_finite() && *cost >= 0.0)
        .or(result.cost);
    if let Some(count) = usage
        .pointer("/server_tool_use/web_search_requests")
        .and_then(nonnegative_token)
    {
        result.web.search_calls = Some(count);
        result.web.used |= count > 0;
    }
    if let Some(count) = usage
        .pointer("/server_tool_use/web_fetch_requests")
        .and_then(nonnegative_token)
    {
        result.web.fetch_calls = Some(count);
        result.web.used |= count > 0;
    }
    // Only a supplied structured split is reported; engine list prices never
    // manufacture a dollar split inside OpenRouter's authoritative total.
    let search_cost = usage
        .pointer("/cost_details/web_search_cost")
        .and_then(Value::as_f64)
        .filter(|cost| cost.is_finite() && *cost >= 0.0);
    let fetch_cost = usage
        .pointer("/cost_details/web_fetch_cost")
        .and_then(Value::as_f64)
        .filter(|cost| cost.is_finite() && *cost >= 0.0);
    if search_cost.is_some() || fetch_cost.is_some() {
        let cost = search_cost.unwrap_or(0.0) + fetch_cost.unwrap_or(0.0);
        result.web.used |=
            search_cost.is_some_and(|cost| cost > 0.0) || fetch_cost.is_some_and(|cost| cost > 0.0);
        if cost.is_finite() {
            result.web.cost.reported_cost_usd = Some(cost);
            result.web.cost.cost_source = Some("provider-reported".into());
        } else {
            result.web.cost.unknown = true;
        }
    }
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

fn map_model(entry: &Value, time: &str) -> Option<Model> {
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

fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "OpenRouter timed out. Check your connection and retry.".into()
    } else {
        format!("Cannot reach OpenRouter: {error}")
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
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default()
        .replace(key, "[redacted]");
    if let Some(message) = web_error(&detail).or_else(|| attachment_error(&detail)) {
        return Err(message.into());
    }
    let general = match status.as_u16() {
        401 | 403 => "OpenRouter rejected the API key. Check it in Settings.",
        402 => "OpenRouter reports insufficient credits or quota.",
        404 => "The selected OpenRouter model is unavailable. Choose another model.",
        429 => "OpenRouter rate limit reached. Retry shortly.",
        400 | 422 => "OpenRouter rejected the request. Check the model and its settings.",
        502 | 503 => "OpenRouter or the model provider is temporarily unavailable.",
        _ => "OpenRouter request failed.",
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

/// Routing failures can arrive as HTTP errors or after an SSE stream starts.
fn attachment_error(detail: &str) -> Option<&'static str> {
    let detail = detail.to_lowercase();
    if detail.contains("no endpoints found") && detail.contains("base64") {
        Some("The selected OpenRouter route cannot accept local/base64 images. Choose another image-capable model or route.")
    } else if detail.contains("ocr") || detail.contains("file-parser") {
        Some("OpenRouter could not process this PDF using the selected native/free route. Scanned PDFs may require OCR; paid OCR is not enabled in Personal Chat.")
    } else {
        None
    }
}

/// Compose current instructions without inserting them into the visible message store.
/// Incomplete assistant turns are excluded so a retry sends only reliable context.
pub fn build_request(
    conversation: &Conversation,
    assistant: Option<&Assistant>,
    personal: &str,
    history: &[Message],
    model: Option<&Model>,
) -> Value {
    let mut messages = Vec::new();
    let instruction_text = instructions(personal, assistant);
    if !instruction_text.is_empty() {
        messages.push(json!({"role":"system", "content": instruction_text }));
    }
    for m in history {
        if m.role != "user" && m.status != "complete" {
            if let Some(context) = super::surface_context(m) {
                messages.push(json!({"role":"assistant","content":context}));
            }
            continue;
        }
        messages.push(json!({"role":m.role, "content":m.input_content.as_ref().cloned().unwrap_or_else(|| json!(m.content))}));
        if let Some(context) = super::surface_context(m) {
            messages.push(json!({"role":"assistant","content":context}));
        }
    }
    let mut body = json!({"model":conversation.model_id,"messages":messages,"stream":true,"usage":{"include":true},"session_id":conversation.id});
    if visible_history(history)
        .flat_map(|m| &m.attachments)
        .any(|a| a.kind == "pdf")
    {
        let native = model
            .and_then(|m| m.metadata["inputModalities"].as_array())
            .is_some_and(|inputs| inputs.iter().any(|i| i == "file"));
        body["plugins"] = json!([{"id":"file-parser","pdf":{"engine":if native { "native" } else { "cloudflare-ai" }}}]);
    }
    let settings = conversation.generation_settings.as_object();
    let supported = model.map(|m| &m.supported_parameters);
    if let Some(settings) = settings {
        let body_map = body.as_object_mut().expect("request is an object");
        for (key, value) in settings {
            if value.is_null() {
                continue;
            }
            let support_key = if key == "max_completion_tokens" {
                "max_tokens"
            } else {
                key.as_str()
            };
            if !["temperature", "top_p", "max_completion_tokens", "reasoning"]
                .contains(&key.as_str())
            {
                continue;
            }
            if key != "reasoning"
                && !supported.is_some_and(|s| s.iter().any(|p| p == support_key || p == key))
            {
                continue;
            }
            if key == "temperature" || key == "top_p" {
                let max = if key == "temperature" { 2.0 } else { 1.0 };
                if !value
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n >= 0.0 && n <= max)
                {
                    continue;
                }
                if model
                    .and_then(|m| m.reasoning.as_ref())
                    .is_some_and(|reasoning| reasoning["sampling_requires_none"] == true)
                    && settings
                        .get("reasoning")
                        .and_then(|reasoning| reasoning["effort"].as_str())
                        != Some("none")
                {
                    continue;
                }
            }
            if key == "max_completion_tokens"
                && !value.as_u64().is_some_and(|n| {
                    n > 0
                        && model
                            .and_then(|m| m.metadata["maxOutputTokens"].as_u64())
                            .is_none_or(|max| n <= max)
                })
            {
                continue;
            }
            if key == "reasoning" {
                let Some(metadata) = model.and_then(|model| model.reasoning.as_ref()) else {
                    continue;
                };
                let mut reason = Map::new();
                if let Some(effort) = value.get("effort").and_then(Value::as_str) {
                    let supported_efforts = metadata.get("supported_efforts");
                    let allowed = supported_efforts.is_some_and(|efforts| {
                        efforts.is_null()
                            || efforts
                                .as_array()
                                .is_some_and(|items| items.iter().any(|item| item == effort))
                    });
                    if ["none", "minimal", "low", "medium", "high", "xhigh", "max"]
                        .contains(&effort)
                        && allowed
                        && !(effort == "none" && metadata["mandatory"] == true)
                    {
                        reason.insert("effort".into(), json!(effort));
                    }
                }
                if reason.is_empty() && metadata["supports_max_tokens"] == true {
                    if let Some(tokens) = value
                        .get("max_tokens")
                        .and_then(Value::as_u64)
                        .filter(|tokens| *tokens > 0)
                    {
                        reason.insert("max_tokens".into(), json!(tokens));
                    }
                }
                if !reason.is_empty() {
                    body_map.insert("reasoning".into(), Value::Object(reason));
                }
            } else {
                body_map.insert(key.clone(), value.clone());
            }
        }
    }
    body
}

pub fn build_web_request(
    conversation: &Conversation,
    assistant: Option<&Assistant>,
    personal: &str,
    history: &[Message],
    model: Option<&Model>,
    settings: &WebSettings,
) -> AppResult<Value> {
    let mut body = build_request(conversation, assistant, personal, history, model);
    if conversation.web_mode == "off" {
        return Ok(body);
    }
    if conversation.web_mode != "auto"
        || !model.is_some_and(|m| m.supported_parameters.iter().any(|p| p == "tools"))
    {
        return Err("Web unavailable for this model/route. The selected OpenRouter model does not expose compatible tool use.".into());
    }
    settings.validate()?;
    body["tools"] = json!([
        {"type":"openrouter:web_search","parameters":{
            "engine":settings.openrouter_search_engine,"max_results":5,
            "max_total_results":settings.max_tool_calls * 5,"max_uses":settings.max_tool_calls}},
        {"type":"openrouter:web_fetch","parameters":{
            "engine":"openrouter","max_uses":settings.max_tool_calls,"max_content_tokens":10000}}
    ]);
    body["max_tool_calls"] = json!(settings.max_tool_calls);
    body["tool_choice"] = json!("auto");
    body["provider"] = json!({"require_parameters":true});
    // Pin each engine's documented default mode so request-time estimates do
    // not depend on a future change to the router's engine-mode default.
    match settings.openrouter_search_engine.as_str() {
        "exa" => body["tools"][0]["parameters"]["mode"] = json!("auto"),
        "parallel" => body["tools"][0]["parameters"]["mode"] = json!("basic"),
        _ => {}
    }
    Ok(body)
}

fn web_error(detail: &str) -> Option<&'static str> {
    let lower = detail.to_lowercase();
    if lower.contains("no endpoints") && (lower.contains("tool") || lower.contains("parameter")) {
        Some("No OpenRouter endpoint compatible with web tools is available. Choose another tool-capable model.")
    } else if lower.contains("engine") && (lower.contains("web") || lower.contains("search")) {
        Some("The configured web search engine is unavailable. Check the Web access setting or OpenRouter workspace restrictions.")
    } else if lower.contains("max_tool_calls") || lower.contains("max_uses") {
        Some("Web access reached the configured tool-call limit. Retry with a larger bounded Web access budget if needed.")
    } else {
        None
    }
}

fn apply_annotations(result: &mut Completion, annotations: &Value) {
    for annotation in annotations.as_array().into_iter().flatten() {
        if annotation["type"] == "url_citation" {
            let text = result.content.clone();
            result.web.citation(annotation, &text, 0);
        }
    }
}

fn finish_web_activity(result: &mut Completion) {
    // OpenRouter documents aggregate server-tool usage, not an execution trace.
    // Do not invent queries, action order or transient search status from it.
    if result.web.used && result.web.activity.is_empty() {
        if result.web.search_calls.is_some_and(|count| count > 0) {
            result.web.activity.push(WebActivity {
                provider_id: "openrouter".into(),
                action: "search".into(),
                engine: result
                    .web
                    .cost
                    .pricing_snapshot
                    .as_ref()
                    .and_then(|p| p["engine"].as_str())
                    .map(str::to_owned),
                sequence: 0,
                ..Default::default()
            });
        }
        if result.web.fetch_calls.is_some_and(|count| count > 0) {
            result.web.activity.push(WebActivity {
                provider_id: "openrouter".into(),
                action: "open_page".into(),
                engine: Some("openrouter".into()),
                sequence: result.web.activity.len() as i64,
                ..Default::default()
            });
        }
    }
}

pub fn add_local_tools(body: &mut Value, definitions: &[crate::tools::ToolDefinition]) {
    if definitions.is_empty() {
        return;
    }
    let mut tools = body["tools"].as_array().cloned().unwrap_or_default();
    tools.extend(definitions.iter().map(|d|json!({"type":"function","function":{"name":d.name,"description":d.description,"parameters":d.input_schema}})));
    body["tools"] = json!(tools);
    body["provider"]["require_parameters"] = json!(true);
}
pub fn continue_with_tools(
    body: &mut Value,
    turn: &ProviderTurn,
    results: &[crate::tools::ToolResult],
) -> AppResult<()> {
    let messages = body["messages"]
        .as_array_mut()
        .ok_or("Invalid OpenRouter continuation messages")?;
    messages.push(turn.continuation.clone());
    messages.extend(results.iter().map(|result|json!({"role":"tool","tool_call_id":result.call_id,"content":serde_json::to_string(result).expect("serialisable tool result")})));
    Ok(())
}

pub async fn stream_completion(
    client: &reqwest::Client,
    key: &str,
    body: Value,
    cancel: watch::Receiver<bool>,
    on_delta: impl FnMut(String),
    on_web_status: impl FnMut(String),
) -> AppResult<ProviderTurn> {
    stream_completion_at(client, key, body, cancel, on_delta, on_web_status, BASE).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn stream_completion_at(
    client: &reqwest::Client,
    key: &str,
    body: Value,
    mut cancel: watch::Receiver<bool>,
    mut on_delta: impl FnMut(String),
    _on_web_status: impl FnMut(String),
    base: &str,
) -> AppResult<ProviderTurn> {
    if *cancel.borrow() {
        return Err("Generation stopped".into());
    }
    let request = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .json(&body)
        .send();
    let response = tokio::select! {
        _ = cancel.changed() => return Err("Generation stopped".into()),
        response = request => response.map_err(network_error)?,
    };
    let response = checked(response, key).await?;
    let mut stream = response.bytes_stream();
    let mut buffer = Vec::new();
    let mut result = Completion {
        web: web::from_request("openrouter", &body),
        ..Default::default()
    };
    // The current router stream does not promise an execution trace. A missing
    // terminal usage counter is unknown, even after a normal [DONE] terminator.
    if result.web.enabled {
        result.web.search_calls = None;
        result.web.fetch_calls = None;
    }
    let mut pending: std::collections::BTreeMap<usize, crate::tools::PendingCall> =
        Default::default();
    let local_tools_enabled = body["tools"]
        .as_array()
        .is_some_and(|items| items.iter().any(|item| item["type"] == "function"));
    let mut reasoning_details = Vec::new();
    let mut reasoning_bytes = 0usize;
    let mut requests_local_tools = false;
    let mut annotations = Vec::new();
    let mut finished = false;
    let mut failure = None;
    'stream: loop {
        tokio::select! {
            _ = cancel.changed() => {
                if *cancel.borrow() { failure = Some("Generation stopped".into()); break; }
            }
            chunk = stream.next() => match chunk {
                Some(Ok(bytes)) => {
                    buffer.extend_from_slice(&bytes);
                    if buffer.len() > 2_000_000 { failure = Some("OpenRouter sent an oversized streaming event".into()); break; }
                    while let Some((end, delimiter)) = event_end(&buffer) {
                        let event = match String::from_utf8(buffer[..end].to_vec()) {
                            Ok(event) => event,
                            Err(_) => { failure = Some("OpenRouter sent invalid UTF-8".into()); break 'stream; }
                        };
                        buffer.drain(..end+delimiter);
                        let data = event.lines().filter_map(|line| line.strip_prefix("data:")).map(str::trim_start).collect::<Vec<_>>().join("\n");
                        if data == "[DONE]" { finished = true; break 'stream; }
                        if data.is_empty() { continue; }
                        let chunk: Value = match serde_json::from_str(&data) {
                            Ok(chunk) => chunk,
                            Err(_) => { failure = Some("OpenRouter sent a malformed streaming response".into()); break 'stream; }
                        };
                        // Usage can accompany an error chunk. Save it first.
                        if let Some(usage) = chunk.get("usage").filter(|v| v.is_object()) { apply_usage(&mut result, usage); }
                        if let Some(error) = chunk.get("error") {
                            let message = error["message"].as_str().unwrap_or("OpenRouter stream failed");
                            failure = Some(web_error(message).or_else(|| attachment_error(message)).map(str::to_owned)
                                .unwrap_or_else(|| format!("OpenRouter stream failed: {}", message.replace(key, "[redacted]").chars().take(500).collect::<String>())));
                            break 'stream;
                        }
                        if let Some(id) = chunk["id"].as_str() { result.request_id = Some(id.into()); }
                        if let Some(model) = chunk["model"].as_str() { result.model = Some(model.into()); }
                        if let Some(tier) = chunk["service_tier"].as_str() { result.service_tier = Some(tier.into()); }
                        if let Some(calls)=chunk.pointer("/choices/0/delta/tool_calls").and_then(Value::as_array).filter(|_|local_tools_enabled) {
                            requests_local_tools |= !calls.is_empty();
                            for fragment in calls {
                                let Some(index)=fragment["index"].as_u64().filter(|i|*i<crate::tools::MAX_TOOL_CALLS_PER_TURN as u64) else {failure=Some("Invalid or excessive tool call index".into());break 'stream;};
                                let call=pending.entry(index as usize).or_default();
                                if let Err(error)=call.append(fragment["id"].as_str(),fragment["function"]["name"].as_str(),fragment["function"]["arguments"].as_str()) {failure=Some(error);break 'stream;}
                            }
                        }
                        if let Some(details)=chunk.pointer("/choices/0/delta/reasoning_details").and_then(Value::as_array).filter(|_|local_tools_enabled) {
                            reasoning_bytes=reasoning_bytes.saturating_add(serde_json::to_vec(details).map_or(256*1024+1,|value|value.len()));
                            if reasoning_bytes>256*1024 {failure=Some("Oversized reasoning continuation".into());break 'stream;}
                            reasoning_details.extend(details.iter().cloned());
                        }
                        if let Some(delta) = chunk.pointer("/choices/0/delta/content").and_then(Value::as_str) {
                            result.content.push_str(delta); on_delta(delta.to_string());
                        }
                        for path in ["/choices/0/delta/annotations", "/choices/0/message/annotations"] {
                            if let Some(items) = chunk.pointer(path).and_then(Value::as_array) {
                                annotations.extend(items.iter().take(1000usize.saturating_sub(annotations.len())).cloned());
                            }
                        }
                        if result.content.is_empty() {
                            if let Some(text) = chunk.pointer("/choices/0/message/content").and_then(Value::as_str) {
                                result.content = text.into(); on_delta(text.into());
                            }
                        }
                    }
                }
                Some(Err(error)) => { failure = Some(format!("OpenRouter stream was interrupted: {error}")); break; }
                None => break,
            }
        }
    }
    apply_annotations(&mut result, &json!(annotations));
    finish_web_activity(&mut result);
    if !finished {
        result.error =
            Some(failure.unwrap_or_else(|| "OpenRouter stream ended before completion".into()));
        if result.web.enabled || result.web.used {
            result.web.cost.unknown = true;
        }
    }
    requests_local_tools |= !pending.is_empty();
    let mut calls = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for call in pending.into_values() {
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
    let mut continuation = json!({"role":"assistant","content":result.content,"tool_calls":calls.iter().map(|c|json!({"id":c.id,"type":"function","function":{"name":c.name,"arguments":crate::tools::canonical_json(&c.arguments)}})).collect::<Vec<_>>()});
    if !reasoning_details.is_empty() {
        continuation["reasoning_details"] = json!(reasoning_details);
    }
    Ok(ProviderTurn {
        completion: result,
        tool_calls: calls,
        requests_local_tools,
        continuation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    fn tool_model(tools: bool) -> Model {
        map_model(&json!({"id":"fixture/neutral","name":"Neutral", "architecture":{"input_modalities":["text","file","image"],"output_modalities":["text"]},"supported_parameters":if tools {json!(["tools","tool_choice"])} else {json!([])}}),"2026-10-04").unwrap()
    }
    fn web_chat(mode: &str) -> Conversation {
        Conversation {
            id: "fixture".into(),
            assistant_id: None,
            title: "Fixture".into(),
            folder_id: None,
            pinned: false,
            archived: false,
            provider_id: "openrouter".into(),
            model_id: "fixture/neutral".into(),
            generation_settings: json!({}),
            web_mode: mode.into(),
            created_at: "".into(),
            updated_at: "".into(),
            branched_from_conversation_id: None,
            branched_from_message_id: None,
        }
    }

    #[test]
    fn hosted_tools_are_metadata_gated_bounded_and_combine_with_rich_input() {
        let model = tool_model(true);
        let settings = WebSettings::default();
        let mut conversation = web_chat("off");
        let mut message = db::draft_message("fixture", "Compare online", vec![]);
        message.attachments.push(crate::attachments::Attachment {
            id: "fixture-pdf".into(),
            original_name: "p.pdf".into(),
            mime_type: "application/pdf".into(),
            kind: "pdf".into(),
            size_bytes: 3,
            sha256: "fixture".into(),
            created_at: "".into(),
            storage_name: "fixture-pdf".into(),
            staged: false,
        });
        message.input_content = Some(
            json!([{ "type":"text","text":"Compare online" },{"type":"file","file":{"filename":"p.pdf","file_data":"data:application/pdf;base64,cGRm"}},{"type":"image_url","image_url":{"url":"data:image/png;base64,cG5n"}}]),
        );
        let ordinary = build_web_request(
            &conversation,
            None,
            "",
            std::slice::from_ref(&message),
            Some(&model),
            &settings,
        )
        .unwrap();
        assert_eq!(
            ordinary,
            build_request(
                &conversation,
                None,
                "",
                std::slice::from_ref(&message),
                Some(&model)
            )
        );
        assert!(ordinary.get("tools").is_none());
        conversation.web_mode = "auto".into();
        for engine in ["auto", "native", "exa", "parallel", "perplexity"] {
            let request = build_web_request(
                &conversation,
                None,
                "",
                std::slice::from_ref(&message),
                Some(&model),
                &WebSettings {
                    openrouter_search_engine: engine.into(),
                    max_tool_calls: 3,
                },
            )
            .unwrap();
            assert_eq!(request["tools"][0]["type"], "openrouter:web_search");
            assert_eq!(request["tools"][0]["parameters"]["engine"], engine);
            assert_eq!(request["tools"][0]["parameters"]["max_results"], 5);
            assert_eq!(request["tools"][0]["parameters"]["max_uses"], 3);
            assert_eq!(request["tools"][1]["type"], "openrouter:web_fetch");
            assert_eq!(request["tools"][1]["parameters"]["engine"], "openrouter");
            assert_eq!(request["tools"][1]["parameters"]["max_uses"], 3);
            assert_eq!(request["max_tool_calls"], 3);
            assert_eq!(request["provider"]["require_parameters"], true);
            assert_eq!(request["tool_choice"], "auto");
            assert_eq!(request["messages"][0]["content"][1]["type"], "file");
            assert_eq!(request["messages"][0]["content"][2]["type"], "image_url");
            assert_eq!(request["plugins"][0]["id"], "file-parser");
            assert_eq!(request["plugins"][0]["pdf"]["engine"], "native");
            assert!(request["plugins"]
                .as_array()
                .unwrap()
                .iter()
                .all(|plugin| plugin["id"] != "web"));
            if engine == "parallel" {
                assert_eq!(request["tools"][0]["parameters"]["mode"], "basic");
            }
        }
        let unsupported = tool_model(false);
        assert!(
            build_web_request(&conversation, None, "", &[], Some(&unsupported), &settings)
                .unwrap_err()
                .contains("compatible tool use")
        );
        assert!(build_web_request(&conversation, None, "", &[], None, &settings).is_err());
        assert!(build_web_request(
            &conversation,
            None,
            "",
            &[],
            Some(&model),
            &WebSettings {
                openrouter_search_engine: "firecrawl".into(),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn cached_capabilities_do_not_guess_model_names() {
        let mut model = tool_model(false);
        model.name = "GPT Claude Gemini".into();
        annotate_model(&mut model);
        assert_eq!(model.metadata["web"]["supportsWebSearch"], false);
        model.supported_parameters.push("tools".into());
        annotate_model(&mut model);
        assert_eq!(model.metadata["web"]["supportsWebSearch"], true);
        assert_eq!(
            model.metadata["web"]["capabilitySource"]["fetchedAt"],
            "2026-10-04"
        );
    }

    #[test]
    fn supplied_web_cost_components_are_independent_usage_evidence() {
        for (details, amount, used) in [
            (json!({"web_search_cost":0.007}), 0.007, true),
            (json!({"web_fetch_cost":0.002}), 0.002, true),
            (
                json!({"web_search_cost":0.007,"web_fetch_cost":0.002}),
                0.009,
                true,
            ),
            (json!({"web_fetch_cost":0.0}), 0.0, false),
        ] {
            let mut done = Completion::default();
            apply_usage(&mut done, &json!({"cost":0.03,"cost_details":details}));
            assert!((done.web.cost.reported_cost_usd.unwrap() - amount).abs() < 1e-12);
            assert_eq!(
                done.web.cost.cost_source.as_deref(),
                Some("provider-reported")
            );
            assert_eq!(done.web.used, used);
            assert!(!done.web.enabled);
            assert_eq!(done.web.search_calls, None);
            assert_eq!(done.web.fetch_calls, None);
            let total = crate::cost::account("openrouter", None, &done);
            assert_eq!(total.reported_cost_usd, Some(0.03));
            assert_eq!(total.estimated_cost_usd, None);
        }
        let mut invalid = Completion::default();
        apply_usage(&mut invalid, &json!({"cost_details":{"web_fetch_cost":-1}}));
        assert_eq!(invalid.web.cost.reported_cost_usd, None);
        assert!(!invalid.web.used);
        apply_usage(
            &mut invalid,
            &json!({"cost_details":{"web_search_cost":f64::MAX,"web_fetch_cost":f64::MAX}}),
        );
        assert_eq!(invalid.web.cost.reported_cost_usd, None);
        assert!(invalid.web.used && invalid.web.cost.unknown);
    }

    #[test]
    fn provider_web_usage_and_annotations_keep_safe_metadata_not_page_content() {
        let mut result = Completion {
            content: "café 😀 [1] and [2]".into(),
            web: web::from_request(
                "openrouter",
                &json!({"tools":[{"type":"openrouter:web_search","parameters":{"engine":"exa"}}]}),
            ),
            ..Default::default()
        };
        apply_usage(
            &mut result,
            &json!({"prompt_tokens":120,"completion_tokens":20,"server_tool_use":{"web_search_requests":2,"web_fetch_requests":1},"cost":0.04,"cost_details":{"web_search_cost":0.014,"web_fetch_cost":0.0}}),
        );
        let text = result.content.clone();
        let first = text.chars().position(|c| c == '[').unwrap();
        let second = text.chars().count() - 3;
        let annotation = |start| json!({"type":"url_citation","url_citation":{"url":"https://example.com","title":"<img src=x onerror=evil>","content":"Full downloaded page must not persist","start_index":start,"end_index":start+3}});
        apply_annotations(
            &mut result,
            &json!([annotation(first),annotation(second),{"type":"url_citation","url_citation":{"url":"file:///tmp/secret","title":"unsafe"}}]),
        );
        finish_web_activity(&mut result);
        assert_eq!(result.cost, Some(0.04));
        assert_eq!(result.web.cost.reported_cost_usd, Some(0.014));
        assert_eq!(result.web.search_calls, Some(2));
        assert_eq!(result.web.fetch_calls, Some(1));
        assert!(result.web.used);
        assert_eq!(result.web.sources.len(), 1);
        assert_eq!(result.web.citations.len(), 2);
        assert!(result.web.warning.is_some());
        assert!(!serde_json::to_string(&result.web)
            .unwrap()
            .contains("Full downloaded page"));
        assert_eq!(result.web.activity.len(), 2);
        assert!(result
            .web
            .activity
            .iter()
            .all(|a| a.query.is_none() && a.tool_call_id.is_none()));
    }

    #[tokio::test]
    async fn router_stream_keeps_citations_cost_and_reliable_usage_without_fake_activity() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0_u8; 8192];
            let _ = socket.read(&mut request).unwrap();
            let events = format!(
                "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                json!({"id":"router_web","choices":[{"delta":{"content":"Latest guide [1]","annotations":[{"type":"url_citation","url_citation":{"url":"https://example.com","title":"Guide","start_index":13,"end_index":16}}]}}]}),
                json!({"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15,"prompt_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"cost":0.032,"server_tool_use":{"web_search_requests":1,"web_fetch_requests":1}}})
            );
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",events.len(),events).unwrap();
        });
        let (_sender, cancel) = watch::channel(false);
        let mut statuses = Vec::new();
        let mut text = String::new();
        let request = build_web_request(
            &web_chat("auto"),
            None,
            "",
            &[],
            Some(&tool_model(true)),
            &WebSettings::default(),
        )
        .unwrap();
        let done = stream_completion_at(
            &reqwest::Client::new(),
            "fixture",
            request,
            cancel,
            |delta| text.push_str(&delta),
            |status| statuses.push(status),
            &format!("http://{address}"),
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert_eq!(text, "Latest guide [1]");
        assert!(statuses.is_empty());
        assert_eq!(done.cost, Some(0.032));
        assert!(done.web.used && done.error.is_none());
        assert_eq!(done.web.search_calls, Some(1));
        assert_eq!(done.web.fetch_calls, Some(1));
        assert_eq!(done.web.citations[0].start_index, Some(13));
        assert!(crate::cost::web_account("openrouter", None, &done).included_in_reported_total);
    }

    #[tokio::test]
    async fn router_usage_on_an_error_chunk_remains_accountable() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0_u8; 8192];
            let _ = socket.read(&mut request).unwrap();
            let event = json!({"error":{"message":"No endpoints compatible with tools"},"usage":{"cost":0.014,"server_tool_use":{"web_search_requests":2,"web_fetch_requests":0}}});
            let events = format!("data: {event}\n\n");
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n{}",events.len(),events).unwrap();
        });
        let (_sender, cancel) = watch::channel(false);
        let request = build_web_request(
            &web_chat("auto"),
            None,
            "",
            &[],
            Some(&tool_model(true)),
            &WebSettings::default(),
        )
        .unwrap();
        let done = stream_completion_at(
            &reqwest::Client::new(),
            "fixture",
            request,
            cancel,
            |_| panic!("No successful text"),
            |_| {},
            &format!("http://{address}"),
        )
        .await
        .unwrap();
        server.join().unwrap();
        assert!(done
            .error
            .as_deref()
            .unwrap()
            .contains("compatible with web tools"));
        assert!(done.content.is_empty());
        assert_eq!(done.cost, Some(0.014));
        assert_eq!(done.web.search_calls, Some(2));
        assert_eq!(
            crate::cost::account("openrouter", None, &done).reported_cost_usd,
            Some(0.014)
        );
    }
    #[test]
    fn local_image_and_pdf_route_errors_are_actionable() {
        assert!(
            attachment_error("No endpoints found that support base64 image input")
                .unwrap()
                .contains("local/base64 images")
        );
        assert!(attachment_error("file-parser OCR processing failed")
            .unwrap()
            .contains("paid OCR is not enabled"));
        assert!(attachment_error("Insufficient credits").is_none());
    }
    #[test]
    fn maps_live_text_metadata_and_preserves_provenance() {
        let entry = json!({"id":"example/model","name":"Example","context_length":100000,
            "architecture":{"input_modalities":["text"],"output_modalities":["text"]},
            "top_provider":{"max_completion_tokens":8192},"supported_parameters":["temperature","max_tokens"],
            "reasoning":{"supported_efforts":["low","high"],"default_effort":"low"},
            "pricing":{"prompt":"0.000001","completion":"0.000004","input_cache_read":"0.0000001","image":"3"}});
        let model = map_model(&entry, "2026-09-30").unwrap();
        assert_eq!(model.metadata["maxOutputTokens"], 8192);
        assert_eq!(model.metadata["pricing"]["input_cache_read"], "0.0000001");
        assert!(model.metadata["pricing"].get("image").is_none());
        assert_eq!(model.metadata["provenance"]["kind"], "openrouter-api");
    }
    #[test]
    fn provider_usage_retains_cache_and_reported_cost() {
        let mut result = Completion::default();
        apply_usage(
            &mut result,
            &json!({"prompt_tokens":120,"completion_tokens":20,"total_tokens":140,
            "prompt_tokens_details":{"cached_tokens":80,"cache_write_tokens":0},
            "completion_tokens_details":{"reasoning_tokens":5},"cost":0.0012}),
        );
        assert_eq!(result.cached_input_tokens, Some(80));
        assert_eq!(result.reasoning_tokens, Some(5));
        assert_eq!(result.cost, Some(0.0012));
    }
    #[test]
    fn instructions_and_settings_are_composed_without_visible_history_changes() {
        let conversation = Conversation {
            id: "c".into(),
            assistant_id: Some("a".into()),
            title: "t".into(),
            folder_id: None,
            pinned: false,
            archived: false,
            provider_id: "openrouter".into(),
            model_id: "provider/model".into(),
            generation_settings: json!({"temperature":0.5,"top_p":0.9,"reasoning":{"effort":"high","max_tokens":2000}}),
            created_at: "".into(),
            updated_at: "".into(),
            branched_from_conversation_id: None,
            branched_from_message_id: None,
            web_mode: "off".into(),
        };
        let assistant = Assistant {
            id: "a".into(),
            name: "Tutor".into(),
            description: "".into(),
            avatar: "".into(),
            instructions: "Give hints".into(),
            provider_id: "openrouter".into(),
            model_id: "provider/model".into(),
            generation_settings: json!({}),
            created_at: "".into(),
            updated_at: "".into(),
        };
        let model = Model {
            provider_id: "openrouter".into(),
            id: "provider/model".into(),
            name: "Model".into(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec!["temperature".into(), "reasoning".into()],
            reasoning: Some(
                json!({"supported_efforts":["high","medium"],"supports_max_tokens":true}),
            ),
            responses_compatible: None,
            fetched_at: "".into(),
            metadata: json!({}),
        };
        let request = build_request(
            &conversation,
            Some(&assistant),
            "Be concise",
            &[],
            Some(&model),
        );
        assert_eq!(
            request["messages"][0]["content"],
            "Personal instructions:\nBe concise\n\nAssistant instructions:\nGive hints"
        );
        assert!(request.get("top_p").is_none());
        assert_eq!(request["reasoning"]["effort"], "high");
        assert!(request["reasoning"].get("max_tokens").is_none());

        let mut restricted = conversation.clone();
        restricted.generation_settings = json!({"reasoning":{"effort":"none","max_tokens":1000}});
        let mut mandatory = model.clone();
        mandatory.reasoning = Some(
            json!({"supported_efforts":["high"],"mandatory":true,"supports_max_tokens":false}),
        );
        let request = build_request(&restricted, Some(&assistant), "", &[], Some(&mandatory));
        assert!(request.get("reasoning").is_none());
        let ordinary = build_request(&conversation, None, "Be concise", &[], Some(&model));
        assert_eq!(
            ordinary["messages"][0]["content"],
            "Personal instructions:\nBe concise"
        );
    }
}
