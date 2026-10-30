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
