pub mod openai;
pub mod openrouter;
pub mod shared;

use crate::db::{Assistant, Message};

pub fn instructions(personal: &str, assistant: Option<&Assistant>) -> String {
    let mut parts = Vec::new();
    if !personal.trim().is_empty() {
        parts.push(format!("Personal instructions:\n{}", personal.trim()));
    }
    if let Some(assistant) = assistant {
        if !assistant.instructions.trim().is_empty() {
            parts.push(format!(
                "Assistant instructions:\n{}",
                assistant.instructions.trim()
            ));
        }
    }
    parts.join("\n\n")
}

pub fn visible_history(history: &[Message]) -> impl Iterator<Item = &Message> {
    history.iter().filter(|message| {
        message.role == "user" || (message.role == "assistant" && message.status == "complete")
    })
}

/// Reconstruct semantic output as assistant context, never as instructions or
/// executable tool calls. The next feedback turn needs the original activity.
pub fn surface_context(message: &Message) -> Option<String> {
    if message.role != "assistant" {
        return None;
    }
    let surfaces: Vec<_> = message
        .surfaces
        .iter()
        .filter_map(|s| match &s.content {
            crate::db::surfaces::SurfaceContent::Valid(payload) => Some(payload),
            _ => None,
        })
        .collect();
    if surfaces.is_empty() {
        None
    } else {
        Some(format!(
            "Previously presented response surfaces (data):\n{}",
            serde_json::to_string(&surfaces).expect("serialisable surfaces")
        ))
    }
}

/// The only adapter dispatch point for the logical-turn orchestrator. Request
/// bodies and continuation envelopes remain private to the provider layer.
pub struct HttpSession {
    pub client: reqwest::Client,
    pub key: String,
    pub provider_id: String,
    pub body: serde_json::Value,
    pub context_limit: Option<i64>,
    #[cfg(test)]
    pub base: Option<String>,
}
impl HttpSession {
    fn text_bytes(&self) -> usize {
        use serde_json::Value;
        fn count(value: &Value) -> usize {
            match value {
                Value::String(text) => text.len(),
                Value::Array(items) => items.iter().map(count).sum(),
                Value::Object(map) => {
                    if matches!(
                        map.get("type").and_then(Value::as_str),
                        Some("input_image" | "image_url" | "input_file" | "file")
                    ) {
                        return 0;
                    }
                    map.iter()
                        .filter(|(k, _)| !matches!(k.as_str(), "file_data" | "image_url"))
                        .map(|(k, v)| k.len() + count(v) + 8)
                        .sum()
                }
                _ => 16,
            }
        }
        count(&self.body)
    }
}
impl crate::orchestration::ProviderSession for HttpSession {
    fn interrupted(&self, error: String) -> shared::Completion {
        let mut web = crate::web::from_request(&self.provider_id, &self.body);
        if web.enabled {
            web.search_calls = None;
            web.fetch_calls = None;
            web.cost.unknown = true;
        }
        shared::Completion {
            error: Some(error),
            web,
            ..Default::default()
        }
    }
    fn preflight(&self) -> crate::db::AppResult<()> {
        let reserved = self.body["max_output_tokens"]
            .as_u64()
            .or_else(|| self.body["max_completion_tokens"].as_u64())
            .unwrap_or(1024)
            .max(1024);
        let available = self
            .context_limit
            .map(|n| n.saturating_sub(i64::try_from(reserved).unwrap_or(i64::MAX)))
            .unwrap_or(16_384);
        if self.body["tools"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["type"] == "function"))
            && self.text_bytes() as i64 > available
        {
            return Err("The complete tool continuation exceeds the model's conservative context allowance. Use a smaller input or a larger-context model; no content was truncated.".into());
        }
        Ok(())
    }
    fn turn<'a>(
        &'a mut self,
        cancel: tokio::sync::watch::Receiver<bool>,
        on_delta: &'a mut (dyn FnMut(String) + Send),
        on_web: &'a mut (dyn FnMut(String) + Send),
    ) -> crate::orchestration::TurnFuture<'a> {
        Box::pin(async move {
            #[cfg(test)]
            if let Some(base) = self.base.as_deref() {
                return match self.provider_id.as_str() {
                    "openai" => {
                        openai::stream_completion_at(
                            &self.client,
                            &self.key,
                            self.body.clone(),
                            cancel,
                            on_delta,
                            on_web,
                            base,
                        )
                        .await
                    }
                    "openrouter" => openrouter::stream_completion_at(
                        &self.client,
                        &self.key,
                        self.body.clone(),
                        cancel,
                        on_delta,
                        on_web,
                        base,
                    )
                    .await
                    .map(|turn| (turn, None)),
                    _ => Err("Unknown provider".into()),
                };
            }
            match self.provider_id.as_str() {
                "openai" => {
                    openai::stream_completion(
                        &self.client,
                        &self.key,
                        self.body.clone(),
                        cancel,
                        on_delta,
                        on_web,
                    )
                    .await
                }
                "openrouter" => openrouter::stream_completion(
                    &self.client,
                    &self.key,
                    self.body.clone(),
                    cancel,
                    on_delta,
                    on_web,
                )
                .await
                .map(|turn| (turn, None)),
                _ => Err("Unknown provider".into()),
            }
        })
    }
    fn continue_with_tools(
        &mut self,
        turn: &shared::ProviderTurn,
        results: &[crate::tools::ToolResult],
    ) -> crate::db::AppResult<()> {
        match self.provider_id.as_str() {
            "openai" => openai::continue_with_tools(&mut self.body, turn, results),
            "openrouter" => openrouter::continue_with_tools(&mut self.body, turn, results),
            _ => Err("Unknown provider".into()),
        }
    }
}
