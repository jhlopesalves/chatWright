//! Chat preflight, provider streaming and authoritative completion persistence.

use crate::{
    attachments, cost,
    db::{self, AppResult, Assistant, Conversation, ConversationPatch, Message, Model},
    providers::{self, openai, openrouter, shared::StreamEvent},
    state::AppState,
    web,
};
use serde::Serialize;
use tauri::{Emitter, State};

fn staged_inputs(state: &AppState, ids: &[String]) -> AppResult<Vec<attachments::Attachment>> {
    if ids.len() > attachments::limits().max_count {
        return Err("Too many attachments (maximum 8)".into());
    }
    let mut inputs = Vec::new();
    for id in ids {
        if inputs.iter().any(|a: &attachments::Attachment| &a.id == id) {
            return Err("Duplicate attachment ID".into());
        }
        let attachment = attachments::get(&state.db, id)?;
        if !attachment.staged {
            return Err("Attachment does not belong to this unsent draft".into());
        }
        inputs.push(attachment);
    }
    Ok(inputs)
}

fn request_model(state: &AppState, conversation: &Conversation) -> AppResult<Option<Model>> {
    let mut model = db::list_models(&state.db)?
        .into_iter()
        .find(|m| m.provider_id == conversation.provider_id && m.id == conversation.model_id);
    if conversation.provider_id == "openai" {
        let direct = model.get_or_insert_with(|| Model {
            provider_id: "openai".into(),
            id: conversation.model_id.clone(),
            name: conversation.model_id.clone(),
            context_length: None,
            prompt_price: None,
            completion_price: None,
            supported_parameters: vec![],
            reasoning: None,
            responses_compatible: None,
            fetched_at: String::new(),
            metadata: serde_json::json!({}),
        });
        openai::annotate_model(direct);
    } else if let Some(model) = model.as_mut() {
        openrouter::annotate_model(model);
    }
    Ok(model)
}

fn prepare_request(
    state: &AppState,
    conversation: &Conversation,
    history: &mut [Message],
    model: Option<&Model>,
    assistant: Option<&Assistant>,
    personal: &str,
) -> AppResult<serde_json::Value> {
    let web = db::web_settings(&state.db)?;
    web::validate_mode(&conversation.web_mode, model)?;
    // Let the existing builders filter unsupported settings before reserving
    // an explicit output budget in the conservative rich-text context guard.
    let settings = match conversation.provider_id.as_str() {
        "openai" => openai::build_web_request(conversation, assistant, personal, &[], &web)?,
        "openrouter" => {
            openrouter::build_web_request(conversation, assistant, personal, &[], model, &web)?
        }
        _ => return Err("Unknown provider".into()),
    };
    let reserved_output = settings["max_output_tokens"]
        .as_u64()
        .or_else(|| settings["max_completion_tokens"].as_u64())
        .unwrap_or(1024);
    // Hosted OpenAI web search has a 128k context ceiling even when the
    // model's ordinary context is larger. Keep its pricing metadata intact.
    let web_context_model =
        if conversation.provider_id == "openai" && conversation.web_mode == "auto" {
            model.cloned().map(|mut model| {
                model.context_length = model.context_length.map(|limit| limit.min(128_000));
                model
            })
        } else {
            None
        };
    attachments::prepare_history(
        &state.attachments,
        &conversation.provider_id,
        web_context_model.as_ref().or(model),
        history,
        &providers::instructions(personal, assistant),
        reserved_output,
    )
    .map_err(|error| {
        if web_context_model.is_some() && error.contains("conservative context allowance") {
            "The full text input exceeds the conservative allowance for OpenAI web search (at most 128,000 tokens, including output). Use a smaller file or set Web to Off; no content was truncated.".into()
        } else {
            error
        }
    })?;
    match conversation.provider_id.as_str() {
        "openai" => openai::build_web_request(conversation, assistant, personal, history, &web),
        "openrouter" => {
            openrouter::build_web_request(conversation, assistant, personal, history, model, &web)
        }
        _ => Err("Unknown provider".into()),
    }
}

#[tauri::command]
pub(crate) fn start_chat(
    state: State<'_, AppState>,
    input: db::StartChatInput,
    content: String,
    attachment_ids: Option<Vec<String>>,
) -> AppResult<db::StartedChat> {
    let generations = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?;
    if input
        .assistant_id
        .as_ref()
        .is_some_and(|id| generations.deleting_assistants.contains_key(id))
    {
        return Err("Assistant is being deleted".into());
    }
    db::setting(&state.db, &format!("{}_api_key", input.provider_id))?
        .filter(|key| !key.is_empty())
        .ok_or_else(|| format!("Add a {} API key in Settings first", input.provider_id))?;
    let ordinary = input.assistant_id.is_none();
    let ids = attachment_ids.unwrap_or_default();
    let preview = Conversation {
        id: "pending".into(),
        assistant_id: input.assistant_id.clone(),
        title: "New conversation".into(),
        folder_id: input.folder_id.clone(),
        pinned: false,
        archived: false,
        provider_id: input.provider_id.clone(),
        model_id: input.model_id.clone(),
        generation_settings: input.generation_settings.clone(),
        web_mode: input.web_mode.clone(),
        created_at: db::now(),
        updated_at: db::now(),
        branched_from_conversation_id: None,
        branched_from_message_id: None,
    };
    let model = request_model(&state, &preview)?;
    let assistant = input
        .assistant_id
        .as_deref()
        .map(|id| db::get_assistant(&state.db, id))
        .transpose()?;
    let personal = db::setting(&state.db, "personal_instructions")?.unwrap_or_default();
    let mut history = vec![db::draft_message(
        "pending",
        content.trim(),
        staged_inputs(&state, &ids)?,
    )];
    prepare_request(
        &state,
        &preview,
        &mut history,
        model.as_ref(),
        assistant.as_ref(),
        &personal,
    )?;
    let started = db::start_chat_with_attachments(&state.db, input, &content, &ids)?;
    drop(generations);
    if ordinary {
        db::set_setting(
            &state.db,
            "quick_chat_route",
            &format!(
                "{}\n{}",
                started.conversation.provider_id, started.conversation.model_id
            ),
        )?;
    }
    Ok(started)
}

#[tauri::command]
pub(crate) fn quick_chat_route(state: State<'_, AppState>) -> AppResult<Option<(String, String)>> {
    Ok(
        db::setting(&state.db, "quick_chat_route")?.and_then(|route| {
            let (provider, model) = route.split_once('\n')?;
            Some((provider.into(), model.into()))
        }),
    )
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SendResult {
    user: Option<Message>,
    assistant: Message,
}

#[tauri::command]
pub(crate) fn send_chat(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    conversation_id: String,
    content: String,
    retry: bool,
    attachment_ids: Option<Vec<String>>,
) -> AppResult<SendResult> {
    let conversation = db::get_conversation(&state.db, &conversation_id)?;
    let key = db::setting(&state.db, &format!("{}_api_key", conversation.provider_id))?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            format!(
                "Add a {} API key in Settings first",
                conversation.provider_id
            )
        })?;
    let assistant = conversation
        .assistant_id
        .as_deref()
        .map(|id| db::get_assistant(&state.db, id))
        .transpose()?;
    let personal = db::setting(&state.db, "personal_instructions")?.unwrap_or_default();
    let model = request_model(&state, &conversation)?;
    let mut generations = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?;
    if generations.deleting.contains_key(&conversation_id) {
        return Err("Conversation is being deleted".into());
    }
    if conversation
        .assistant_id
        .as_ref()
        .is_some_and(|id| generations.deleting_assistants.contains_key(id))
    {
        return Err("Assistant is being deleted".into());
    }
    if generations.active.contains_key(&conversation_id) {
        return Err("A response is already generating in this conversation".into());
    }
    let ids = attachment_ids.unwrap_or_default();
    if retry && !ids.is_empty() {
        return Err("Retry uses the persisted message attachments".into());
    }
    let mut history = db::list_messages(&state.db, &conversation_id)?;
    let is_first_user_message = !history.iter().any(|m| m.role == "user");
    if retry {
        if is_first_user_message {
            return Err("No user message to retry".into());
        }
    } else {
        if content.trim().is_empty() && ids.is_empty() {
            return Err("Message is empty".into());
        }
        history.push(db::draft_message(
            &conversation_id,
            content.trim(),
            staged_inputs(&state, &ids)?,
        ));
    }
    // All preflight checks happen before any new row or paid request exists.
    let body = prepare_request(
        &state,
        &conversation,
        &mut history,
        model.as_ref(),
        assistant.as_ref(),
        &personal,
    )?;
    let rich_router_input = conversation.provider_id == "openrouter"
        && history
            .iter()
            .flat_map(|message| &message.attachments)
            .any(|attachment| attachment.kind != "text");
    let user = if retry {
        None
    } else {
        Some(db::insert_user_message(
            &state.db,
            &conversation_id,
            content.trim(),
            &ids,
        )?)
    };
    if is_first_user_message && conversation.title == "New conversation" {
        let title = if content.trim().is_empty() {
            "Attached files".into()
        } else {
            content
                .trim()
                .chars()
                .take(56)
                .collect::<String>()
                .replace('\n', " ")
        };
        db::update_conversation(
            &state.db,
            &conversation_id,
            ConversationPatch {
                title: Some(title),
                folder_id: None,
                pinned: None,
                archived: None,
                provider_id: None,
                model_id: None,
                generation_settings: None,
                web_mode: None,
            },
        )?;
    }
    let placeholder = db::insert_message(
        &state.db,
        &conversation_id,
        "assistant",
        "",
        "partial",
        Some(&conversation.provider_id),
        Some(&conversation.model_id),
    )?;
    let (rx, finished) = generations.register(&conversation_id)?;
    drop(generations);
    let database = state.db.clone();
    let client = state.client.clone();
    let generations = state.generations.clone();
    let message_id = placeholder.id.clone();
    let event_conversation_id = conversation_id.clone();
    let provider_id = conversation.provider_id.clone();
    tauri::async_runtime::spawn(async move {
        let mut partial = String::new();
        let emit_delta = |delta: String, partial: &mut String| {
            partial.push_str(&delta);
            let _ = app.emit(
                "chat-stream",
                StreamEvent {
                    conversation_id: event_conversation_id.clone(),
                    message_id: message_id.clone(),
                    delta,
                    done: false,
                    error: None,
                    web_status: None,
                },
            );
        };
        let emit_web_status = |status: String| {
            let _ = app.emit(
                "chat-stream",
                StreamEvent {
                    conversation_id: event_conversation_id.clone(),
                    message_id: message_id.clone(),
                    delta: String::new(),
                    done: false,
                    error: None,
                    web_status: Some(status),
                },
            );
        };
        let request_web = web::from_request(&provider_id, &body);
        let result = if provider_id == "openai" {
            openai::stream_completion(
                &client,
                &key,
                body,
                rx,
                |delta| emit_delta(delta, &mut partial),
                emit_web_status,
            )
            .await
        } else {
            openrouter::stream_completion(
                &client,
                &key,
                body,
                rx,
                |delta| emit_delta(delta, &mut partial),
                emit_web_status,
            )
            .await
            .map(|done| (done, None))
        };
        let mut error = result.as_ref().err().cloned().or_else(|| {
            result
                .as_ref()
                .ok()
                .and_then(|(done, _)| done.error.clone())
        });
        match result {
            Ok((mut done, provider_state)) => {
                if done.error.is_none() && done.content.trim().is_empty() {
                    done.error = Some("The provider returned no assistant answer. Any recorded usage and web activity remain available in Usage.".into());
                    error = done.error.clone();
                }
                let mut completed_model = model.clone();
                if let Some(actual_id) = done.model.as_deref() {
                    if provider_id == "openai" {
                        if let Some(known) = &mut completed_model {
                            known.id = actual_id.into();
                            openai::annotate_model(known);
                        }
                    } else if completed_model
                        .as_ref()
                        .is_some_and(|known| known.id != actual_id)
                    {
                        completed_model = None;
                    }
                }
                // Rich OpenRouter routes can have non-token pricing dimensions.
                // Reported cost remains authoritative; absent that, do not guess
                // a binary-input surcharge from a text-only catalogue snapshot.
                let accounting_model = if rich_router_input {
                    None
                } else {
                    completed_model.as_ref()
                };
                done.web.cost = cost::web_account(&provider_id, accounting_model, &done);
                let accounting = cost::account(&provider_id, accounting_model, &done);
                if let Err(persist_error) = db::finish_message(
                    &database,
                    &message_id,
                    db::MessageOutcome {
                        content: &done.content,
                        status: if done.error.is_none() {
                            "complete"
                        } else if done.content.is_empty() {
                            "failed"
                        } else {
                            "partial"
                        },
                        model: if provider_id == "openai" {
                            None
                        } else {
                            done.model.as_deref()
                        },
                        prompt_tokens: done.prompt_tokens,
                        completion_tokens: done.completion_tokens,
                        reasoning_tokens: done.reasoning_tokens,
                        cost_usd: match (
                            accounting.reported_cost_usd,
                            accounting.estimated_cost_usd,
                        ) {
                            (Some(reported), Some(estimated)) => Some(reported + estimated),
                            (reported, estimated) => reported.or(estimated),
                        },
                        request_id: done.request_id.as_deref(),
                        error: done.error.as_deref(),
                        provider_state: provider_state.as_deref(),
                        accounting: Some(&accounting),
                        web: (done.web.enabled || done.web.used).then_some(&done.web),
                    },
                ) {
                    eprintln!("Could not persist response: {persist_error}");
                    error = Some(format!(
                        "Could not save the response locally: {persist_error}"
                    ));
                }
            }
            Err(ref message) => {
                let mut unknown_web = request_web;
                if unknown_web.enabled {
                    unknown_web.search_calls = None;
                    unknown_web.fetch_calls = None;
                    unknown_web.cost.unknown = true;
                }
                if let Err(persist_error) = db::finish_message(
                    &database,
                    &message_id,
                    db::MessageOutcome {
                        content: &partial,
                        status: if partial.is_empty() {
                            "failed"
                        } else {
                            "partial"
                        },
                        model: None,
                        prompt_tokens: None,
                        completion_tokens: None,
                        reasoning_tokens: None,
                        cost_usd: None,
                        request_id: None,
                        error: Some(message),
                        provider_state: None,
                        accounting: None,
                        web: unknown_web.enabled.then_some(&unknown_web),
                    },
                ) {
                    eprintln!("Could not persist interrupted response: {persist_error}");
                    error = Some(format!(
                        "{message}. Could not save the response locally: {persist_error}"
                    ));
                }
            }
        }
        let _ = app.emit(
            "chat-stream",
            StreamEvent {
                conversation_id: event_conversation_id.clone(),
                message_id,
                delta: String::new(),
                done: true,
                error,
                web_status: None,
            },
        );
        if let Ok(mut generations) = generations.lock() {
            generations.active.remove(&event_conversation_id);
        }
        let _ = finished.send(true);
    });
    Ok(SendResult {
        user,
        assistant: placeholder,
    })
}

#[tauri::command]
pub(crate) fn stop_chat(state: State<'_, AppState>, conversation_id: String) -> AppResult<()> {
    if let Some((sender, _)) = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?
        .active
        .get(&conversation_id)
    {
        let _ = sender.send(true);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generation::Generations;
    use std::sync::{Arc, Mutex};

    #[test]
    fn unloaded_ui_history_still_replays_attachments_web_and_reasoning_to_providers() {
        let root =
            std::env::temp_dir().join(format!("personal-chat-paged-context-{}", db::new_id()));
        std::fs::create_dir_all(&root).unwrap();
        {
            let state = AppState {
                db: Arc::new(db::open(&root.join("test.sqlite3")).unwrap()),
                attachments: attachments::Store::new(root.join("attachments")).unwrap(),
                client: reqwest::Client::new(),
                generations: Arc::new(Mutex::new(Generations::default())),
            };
            let files: [(&str, &[u8]); 3] = [
                ("old.md", b"# Exact historical attachment\r\n  spacing"),
                (
                    "old.png",
                    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/icons/32x32.png")),
                ),
                ("old.pdf", b"%PDF-1.7\nSynthetic historical fixture\n%%EOF"),
            ];
            let mut ids = Vec::new();
            for (name, bytes) in files {
                let id = state
                    .attachments
                    .begin(name.into(), bytes.len() as u64)
                    .unwrap();
                state.attachments.append(&id, bytes).unwrap();
                ids.push(state.attachments.finish(&state.db, &id).unwrap().id);
            }
            let start = db::start_chat_with_attachments(
                &state.db,
                db::StartChatInput {
                    assistant_id: None,
                    folder_id: None,
                    provider_id: "openai".into(),
                    model_id: "gpt-6.1-sol".into(),
                    generation_settings: serde_json::json!({}),
                    web_mode: "auto".into(),
                },
                "Original question outside the UI window",
                &ids,
            )
            .unwrap();
            let reply = db::insert_message(
                &state.db,
                &start.conversation.id,
                "assistant",
                "Historical sourced answer",
                "partial",
                Some("openai"),
                Some("gpt-6.1-sol"),
            )
            .unwrap();
            let web = web::WebResult {
                enabled: true,
                used: true,
                sources: vec![web::WebSource {
                    id: "s".into(),
                    url: "https://example.com/history".into(),
                    title: "Historical source".into(),
                    cited: true,
                    position: 0,
                }],
                citations: vec![web::Citation {
                    source_id: "s".into(),
                    start_index: Some(0),
                    end_index: Some(25),
                    position: 0,
                    index_unit: "unicode-scalar".into(),
                }],
                ..Default::default()
            };
            db::finish_message(&state.db, &reply.id, db::MessageOutcome {
                content: "Historical sourced answer", status: "complete", model: None,
                prompt_tokens: None, completion_tokens: None, reasoning_tokens: None, cost_usd: None, request_id: None, error: None,
                provider_state: Some(r#"[{"type":"reasoning","id":"old-reasoning","encrypted_content":"opaque-history"},{"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"Historical sourced answer"}]}]"#),
                accounting: None, web: Some(&web),
            }).unwrap();
            for i in 2..1000 {
                db::insert_message(
                    &state.db,
                    &start.conversation.id,
                    if i % 2 == 0 { "user" } else { "assistant" },
                    &format!("Later turn {i}"),
                    "complete",
                    None,
                    None,
                )
                .unwrap();
            }
            let page = db::message_page(
                &state.db,
                &start.conversation.id,
                db::MessagePageInput::default(),
            )
            .unwrap();
            assert_eq!(page.messages.len(), 120);
            assert!(!page
                .messages
                .iter()
                .any(|m| m.id == start.user.id || m.id == reply.id));
            assert_eq!(page.history_input.len(), 3);
            // This is the same full-history loader and preflight used by send_chat.
            let mut history = db::list_messages(&state.db, &start.conversation.id).unwrap();
            assert_eq!(history.len(), 1000);
            assert_eq!(
                history[1].web.as_ref().unwrap().sources[0].url,
                "https://example.com/history"
            );
            let model = request_model(&state, &start.conversation).unwrap();
            let request = prepare_request(
                &state,
                &start.conversation,
                &mut history,
                model.as_ref(),
                None,
                "Current instructions",
            )
            .unwrap();
            let body = request.to_string();
            assert!(body.contains("Original question outside the UI window"));
            assert!(body.contains("Exact historical attachment"));
            assert!(body.contains("data:image/png;base64,"));
            assert!(body.contains("data:application/pdf;base64,"));
            assert!(body.contains("opaque-history") && body.contains("final_answer"));
            assert!(body.contains("Historical sourced answer"));
            assert_eq!(request["store"], false);
            // Switching provider still replays the same old structured files and
            // sourced text, without sending OpenAI-specific continuation state.
            let mut router = start.conversation.clone();
            router.provider_id = "openrouter".into();
            router.model_id = "fixture".into();
            router.web_mode = "off".into();
            let mut router_model = model.unwrap();
            router_model.provider_id = "openrouter".into();
            router_model.id = "fixture".into();
            let request =
                prepare_request(&state, &router, &mut history, Some(&router_model), None, "")
                    .unwrap();
            let body = request.to_string();
            assert!(
                body.contains("Original question outside the UI window")
                    && body.contains("Historical sourced answer")
            );
            assert!(
                body.contains("data:image/png;base64,")
                    && body.contains("data:application/pdf;base64,")
            );
            assert!(!body.contains("opaque-history"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn web_preflight_keeps_unsent_chats_lazy_and_uses_persisted_budget() {
        let root =
            std::env::temp_dir().join(format!("personal-chat-web-preflight-{}", db::new_id()));
        std::fs::create_dir_all(&root).unwrap();
        {
            let state = AppState {
                db: Arc::new(db::open(&root.join("test.sqlite3")).unwrap()),
                attachments: attachments::Store::new(root.join("attachments")).unwrap(),
                client: reqwest::Client::new(),
                generations: Arc::new(Mutex::new(Generations::default())),
            };
            let mut conversation = Conversation {
                id: "pending".into(),
                assistant_id: None,
                title: "New conversation".into(),
                folder_id: None,
                pinned: false,
                archived: false,
                provider_id: "openai".into(),
                model_id: "undocumented-model".into(),
                generation_settings: serde_json::json!({}),
                web_mode: "auto".into(),
                created_at: db::now(),
                updated_at: db::now(),
                branched_from_conversation_id: None,
                branched_from_message_id: None,
            };
            let mut history = vec![db::draft_message(
                "pending",
                "Current documentation?",
                vec![],
            )];
            let model = request_model(&state, &conversation).unwrap();
            assert!(prepare_request(
                &state,
                &conversation,
                &mut history,
                model.as_ref(),
                None,
                ""
            )
            .unwrap_err()
            .contains("Web unavailable"));
            assert!(db::list_conversations(&state.db).unwrap().is_empty());
            assert_eq!(history[0].content, "Current documentation?");

            conversation.web_mode = "off".into();
            let ordinary = prepare_request(
                &state,
                &conversation,
                &mut history,
                model.as_ref(),
                None,
                "",
            )
            .unwrap();
            assert!(ordinary.get("tools").is_none());
            assert_eq!(ordinary["store"], false);

            conversation.model_id = "gpt-6.1-sol".into();
            conversation.web_mode = "auto".into();
            db::save_web_settings(
                &state.db,
                &web::WebSettings {
                    max_tool_calls: 5,
                    ..Default::default()
                },
            )
            .unwrap();
            let model = request_model(&state, &conversation).unwrap();
            let request = prepare_request(
                &state,
                &conversation,
                &mut history,
                model.as_ref(),
                None,
                "",
            )
            .unwrap();
            assert_eq!(request["max_tool_calls"], 5);
            assert_eq!(request["tools"][0]["type"], "web_search");
            assert_eq!(request["tool_choice"], "auto");
            assert!(db::list_conversations(&state.db).unwrap().is_empty());

            let bytes = vec![b'a'; 150_000];
            let id = state
                .attachments
                .begin("large.txt".into(), bytes.len() as u64)
                .unwrap();
            for chunk in bytes.chunks(64 * 1024) {
                state.attachments.append(&id, chunk).unwrap();
            }
            let attachment = state.attachments.finish(&state.db, &id).unwrap();
            let mut large_history = vec![db::draft_message("pending", "Compare", vec![attachment])];
            let mut wide_model = model.unwrap();
            wide_model.context_length = Some(1_000_000);
            assert!(prepare_request(
                &state,
                &conversation,
                &mut large_history,
                Some(&wide_model),
                None,
                ""
            )
            .unwrap_err()
            .contains("OpenAI web search"));
            assert_eq!(wide_model.context_length, Some(1_000_000));
            conversation.web_mode = "off".into();
            let ordinary = prepare_request(
                &state,
                &conversation,
                &mut large_history,
                Some(&wide_model),
                None,
                "",
            )
            .unwrap();
            assert!(ordinary.get("tools").is_none());
            assert_eq!(
                ordinary["input"][0]["content"][2]["text"]
                    .as_str()
                    .unwrap()
                    .len(),
                150_000
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
