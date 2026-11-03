//! Complete eligible attachment replay and conservative context validation.
use super::{is_office, limits, Attachment, Store};
use crate::{
    db::{self, AppResult, Db, Message, Model},
    providers::visible_history,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::collections::HashMap;

/// Check the whole visible history before reading bytes or committing a draft.
pub fn validate_modalities(
    provider: &str,
    model: Option<&Model>,
    history: &[Message],
) -> AppResult<()> {
    for attachment in visible_history(history).flat_map(|m| &m.attachments) {
        let modality = match attachment.kind.as_str() {
            "text" | "document" | "spreadsheet" | "presentation" => continue,
            "image" => "image",
            "pdf" if provider == "openrouter" => continue,
            "pdf" => "file",
            _ => return Err("Invalid attachment kind".into()),
        };
        let inputs = model.and_then(|m| m.metadata["inputModalities"].as_array());
        let known = inputs.is_some();
        if !inputs.is_some_and(|items| items.iter().any(|value| value == modality)) {
            return Err(format!("This conversation contains {modality} input ({}), but the selected model's {modality}-input capability is {}. Choose a compatible model.",attachment.original_name, if known { "unsupported" } else { "not verified" }));
        }
    }
    Ok(())
}

fn text_label(attachment: &Attachment) -> String {
    format!(
        "Attached user {}: {}\nThe next text part is {}.",
        if attachment.kind == "text" {
            "file"
        } else {
            &attachment.kind
        },
        attachment.original_name,
        if attachment.kind == "text" {
            "this file's contents"
        } else {
            "the complete locally extracted contents"
        }
    )
}

/// Two bounded queries per preparation, independent of file/message count.
/// Read lengths first so highly compressed workbooks cannot collectively force
/// a large allocation before the conservative model-context guard rejects them.
fn history_extractions(
    db: &Db,
    history: &[Message],
    model: Option<&Model>,
    instructions: &str,
    reserved_output: u64,
    total: u64,
) -> AppResult<HashMap<String, String>> {
    let ids: std::collections::BTreeSet<_> = visible_history(history)
        .flat_map(|m| &m.attachments)
        .filter(|a| is_office(&a.kind))
        .map(|a| a.id.as_str())
        .collect();
    let selection = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    let lengths: HashMap<String, u64> = if ids.is_empty() {
        HashMap::new()
    } else {
        db::with_db(db, |c| {
            let mut stmt=c.prepare("SELECT attachment_id,length(CAST(text AS BLOB)) FROM attachment_extractions WHERE extractor_version=1 AND attachment_id IN (SELECT value FROM json_each(?1))")?;
            let result = stmt
                .query_map([&selection], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect();
            result
        })?
    };
    let mut text_bytes = instructions.len() as u64;
    for message in visible_history(history) {
        text_bytes = text_bytes.saturating_add(message.content.len() as u64);
        for attachment in &message.attachments {
            let size = if attachment.kind == "text" {
                attachment.size_bytes
            } else if is_office(&attachment.kind) {
                *lengths.get(&attachment.id).ok_or(
                    "Missing or obsolete local Office extraction; select the original file again",
                )?
            } else {
                continue;
            };
            text_bytes = text_bytes
                .saturating_add(size)
                .saturating_add(text_label(attachment).len() as u64);
        }
    }
    // UTF-8 bytes conservatively bound ordinary byte-based text tokens; binary
    // image/PDF tokens remain provider-specific, as in the existing preflight.
    if total > 0 {
        let available = model.and_then(|m| m.context_length).map(|context| {
            context.saturating_sub(i64::try_from(reserved_output.max(1024)).unwrap_or(i64::MAX))
        });
        if available.is_some_and(|n| n < 0 || text_bytes > n as u64) {
            return Err("The full text input exceeds this model's conservative context allowance. Use a larger-context model or a smaller file; no content was truncated.".into());
        }
        if available.is_none() && text_bytes > 16_384 {
            return Err("This model's context limit is unverified. Use a documented model for this much attached text; no content was truncated.".into());
        }
    }
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    db::with_db(db, |c| {
        let mut stmt=c.prepare("SELECT attachment_id,text FROM attachment_extractions WHERE extractor_version=1 AND attachment_id IN (SELECT value FROM json_each(?1))")?;
        let result = stmt
            .query_map([&selection], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect();
        result
    })
}

pub fn prepare_history(
    db: &Db,
    store: &Store,
    provider: &str,
    model: Option<&Model>,
    history: &mut [Message],
    instructions: &str,
    reserved_output: u64,
) -> AppResult<()> {
    validate_modalities(provider, model, history)?;
    let total = visible_history(history)
        .flat_map(|m| &m.attachments)
        .map(|a| a.size_bytes)
        .sum::<u64>();
    if total > limits().max_combined_bytes {
        return Err("Conversation attachments exceed the 20 MiB replay limit. Branch before the excess attachments or start a new chat.".into());
    }
    let extractions =
        history_extractions(db, history, model, instructions, reserved_output, total)?;
    for message in history
        .iter_mut()
        .filter(|m| m.role == "user" || m.status == "complete")
    {
        if message.attachments.is_empty() {
            continue;
        }
        let text_type = if provider == "openai" {
            "input_text"
        } else {
            "text"
        };
        let mut parts = vec![json!({"type":text_type,"text":message.content})];
        for attachment in &message.attachments {
            let bytes = store.read(attachment)?;
            match attachment.kind.as_str() {
                "text" | "document" | "spreadsheet" | "presentation" => {
                    let text = if attachment.kind == "text" {
                        String::from_utf8(bytes).map_err(|_| "Attachment is not UTF-8")?
                    } else {
                        extractions
                            .get(&attachment.id)
                            .ok_or("Missing local Office extraction")?
                            .clone()
                    };
                    // A separate header and content part preserve every file byte
                    // and its order without interpolating it into instructions.
                    parts.push(json!({"type":text_type,"text":text_label(attachment)}));
                    parts.push(json!({"type":text_type,"text":text}));
                }
                "image" => {
                    let url = format!(
                        "data:{};base64,{}",
                        attachment.mime_type,
                        STANDARD.encode(bytes)
                    );
                    parts.push(if provider == "openai" {
                        json!({"type":"input_image","image_url":url,"detail":"auto"})
                    } else {
                        json!({"type":"image_url","image_url":{"url":url}})
                    });
                }
                "pdf" => {
                    let data = format!("data:application/pdf;base64,{}", STANDARD.encode(bytes));
                    parts.push(if provider == "openai" { json!({"type":"input_file","filename":attachment.original_name,"file_data":data}) } else { json!({"type":"file","file":{"filename":attachment.original_name,"file_data":data}}) });
                }
                _ => return Err("Unsupported attachment metadata".into()),
            }
        }
        message.input_content = Some(json!(parts));
    }
    Ok(())
}
