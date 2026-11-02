use serde::Serialize;
use serde_json::Value;

pub fn nonnegative_token(value: &Value) -> Option<i64> {
    value.as_i64().filter(|tokens| *tokens >= 0)
}

/// Provider-independent result stored against an assistant turn.
#[derive(Default)]
pub struct Completion {
    pub content: String,
    pub model: Option<String>,
    pub request_id: Option<String>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub cached_input_tokens: Option<i64>,
    pub cache_write_input_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub service_tier: Option<String>,
    pub cost: Option<f64>,
    pub web: crate::web::WebResult,
    /// A failed/cancelled request may still return trustworthy usage/provenance.
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamEvent {
    pub conversation_id: String,
    pub message_id: String,
    pub delta: String,
    pub done: bool,
    pub error: Option<String>,
    pub web_status: Option<String>,
}

/// Return the boundary of the first complete SSE event in a byte buffer.
pub fn event_end(bytes: &[u8]) -> Option<(usize, usize)> {
    for index in 0..bytes.len().saturating_sub(1) {
        if bytes[index..].starts_with(b"\r\n\r\n") {
            return Some((index, 4));
        }
        if bytes[index..].starts_with(b"\n\n") {
            return Some((index, 2));
        }
    }
    None
}

/// One provider invocation can finish an answer or request local functions.
/// Continuation is adapter-owned; orchestration never interprets wire JSON.
pub struct ProviderTurn {
    pub completion: Completion,
    pub tool_calls: Vec<crate::tools::ToolCall>,
    /// Includes malformed/incomplete tool intent, whose text must stay hidden.
    pub requests_local_tools: bool,
    pub(super) continuation: serde_json::Value,
}
impl std::ops::Deref for ProviderTurn {
    type Target = Completion;
    fn deref(&self) -> &Completion {
        &self.completion
    }
}
impl std::ops::DerefMut for ProviderTurn {
    fn deref_mut(&mut self) -> &mut Completion {
        &mut self.completion
    }
}
#[cfg(test)]
impl ProviderTurn {
    pub(crate) fn fixture(completion: Completion, tool_calls: Vec<crate::tools::ToolCall>) -> Self {
        Self {
            requests_local_tools: !tool_calls.is_empty(),
            completion,
            tool_calls,
            continuation: serde_json::Value::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::event_end;

    #[test]
    fn sse_framing_preserves_split_utf8_and_crlf() {
        let event = "data: {\"text\":\"café\"}\r\n\r\n".as_bytes();
        let split = event.iter().position(|byte| *byte == 0xc3).unwrap() + 1;
        let mut buffer = event[..split].to_vec();
        assert!(event_end(&buffer).is_none());
        buffer.extend_from_slice(&event[split..]);
        let (end, delimiter) = event_end(&buffer).unwrap();
        assert_eq!(delimiter, 4);
        assert_eq!(
            String::from_utf8(buffer[..end].to_vec()).unwrap(),
            "data: {\"text\":\"café\"}"
        );
    }
}
