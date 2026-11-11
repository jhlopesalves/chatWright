//! Chat preflight, provider streaming and authoritative completion persistence.

use crate::{
    attachments,
    db::{self, AppResult, Assistant, Conversation, Message, Model},
    generation::{RequestMode, RequestPolicy, Reservation},
    providers::{self, openai, openrouter, shared::StreamEvent},
    state::AppState,
    web,
};
use tauri::{Emitter, State};

fn checked_modes(modes: Vec<RequestMode>) -> AppResult<Vec<RequestMode>> {
    if modes.len() > 2 || (modes.len() == 2 && modes[0] == modes[1]) {
        return Err("Invalid request mode selection.".into());
    }
    Ok(modes)
}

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
    let turn = history.iter().rev().find(|message| message.role == "user");
    let policy =
        RequestPolicy::from_modes(turn.map(|m| m.request_modes.as_slice()).unwrap_or_default());
    if (policy.study || policy.visual)
        && !model.is_some_and(|m| m.metadata["tools"]["supportsFunctions"] == true)
    {
        return Err("Study and Visual require a model with verified tool support.".into());
    }
    let tools = state.tools.select(&policy.tools())?;
    tools.preflight(model)?;
    let mut effective_conversation = conversation.clone();
    if turn.is_some_and(|m| m.study_response) {
        effective_conversation.web_mode = "off".into();
    }
    let conversation = &effective_conversation;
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
    let mut budget_instructions = providers::instructions(personal, assistant);
    budget_instructions.push_str(&policy.instructions());
    for message in history.iter() {
        if let Some(context) = providers::surface_context(message) {
            budget_instructions.push_str(&context);
        }
    }
    attachments::prepare_history(
        &state.db,
        &state.attachments,
        &conversation.provider_id,
        web_context_model.as_ref().or(model),
        history,
        &budget_instructions,
        reserved_output,
    )
    .map_err(|error| {
        if web_context_model.is_some() && error.contains("conservative context allowance") {
            "The full text input exceeds the conservative allowance for OpenAI web search (at most 128,000 tokens, including output). Use a smaller file or set Web to Off; no content was truncated.".into()
        } else {
            error
        }
    })?;
    let mut body = match conversation.provider_id.as_str() {
        "openai" => openai::build_web_request(conversation, assistant, personal, history, &web),
        "openrouter" => {
            openrouter::build_web_request(conversation, assistant, personal, history, model, &web)
        }
        _ => Err("Unknown provider".into()),
    }?;
    policy.apply(&conversation.provider_id, &mut body);
    let definitions = tools.definitions();
    match conversation.provider_id.as_str() {
        "openai" => openai::add_local_tools(&mut body, &definitions),
        "openrouter" => openrouter::add_local_tools(&mut body, &definitions),
        _ => unreachable!(),
    }
    use crate::orchestration::ProviderSession;
    providers::HttpSession {
        client: state.client.clone(),
        key: String::new(),
        provider_id: conversation.provider_id.clone(),
        body: body.clone(),
        context_limit: web_context_model
            .as_ref()
            .or(model)
            .and_then(|m| m.context_length),
        #[cfg(test)]
        base: None,
    }
    .preflight()?;
    Ok(body)
}

#[tauri::command]
pub(crate) async fn start_chat(
    state: State<'_, AppState>,
    preparation_id: String,
    operation_id: String,
    input: db::StartChatInput,
    content: String,
    attachment_ids: Option<Vec<String>>,
    request_modes: Option<Vec<RequestMode>>,
) -> AppResult<db::StartedChat> {
    let state = state.inner().clone();
    validate_pending_identity(&preparation_id)?;
    let reservation = Reservation::claim(
        &state.generations,
        &preparation_id,
        input.assistant_id.as_deref(),
        &operation_id,
    )?;
    tauri::async_runtime::spawn_blocking(move || {
        start_prepared(
            &state,
            reservation,
            input,
            content,
            attachment_ids,
            request_modes,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
fn pending_reservation(
    state: &AppState,
    id: &str,
    assistant: Option<&str>,
) -> AppResult<Reservation> {
    validate_pending_identity(id)?;
    Reservation::new(&state.generations, id, assistant)
}

fn validate_pending_identity(id: &str) -> AppResult<()> {
    if id
        .strip_prefix("pending:")
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
        .is_none()
    {
        return Err("Invalid pending preparation identity".into());
    }
    Ok(())
}

fn start_prepared(
    state: &AppState,
    reservation: Reservation,
    input: db::StartChatInput,
    content: String,
    attachment_ids: Option<Vec<String>>,
    request_modes: Option<Vec<RequestMode>>,
) -> AppResult<db::StartedChat> {
    reservation.check_cancelled()?;
    db::setting(&state.db, &format!("{}_api_key", input.provider_id))?
        .filter(|key| !key.is_empty())
        .ok_or_else(|| format!("Add a {} API key in Settings first", input.provider_id))?;
    let ids = attachment_ids.unwrap_or_default();
    let preview = Conversation {
        id: reservation.id().into(),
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
    let model = request_model(state, &preview)?;
    let assistant = input
        .assistant_id
        .as_deref()
        .map(|id| db::get_assistant(&state.db, id))
        .transpose()?;
    let personal = db::setting(&state.db, "personal_instructions")?.unwrap_or_default();
    let modes = checked_modes(request_modes.unwrap_or_default())?;
    let mut history = vec![db::draft_message(
        &preview.id,
        content.trim(),
        staged_inputs(state, &ids)?,
    )];
    history[0].request_modes = modes.clone();
    prepare_request(
        state,
        &preview,
        &mut history,
        model.as_ref(),
        assistant.as_ref(),
        &personal,
    )?;
    #[cfg(test)]
    preparation_barrier();
    reservation.check_cancelled()?;
    let started = db::start_chat_with_request(&state.db, input, &content, &ids, &modes, || {
        reservation.check_cancelled()
    })?;
    // Cancellation can arrive during the bounded SQLite transaction. A pending
    // start has not been acknowledged or promoted yet, so remove it before release.
    if let Err(error) = reservation.check_cancelled() {
        db::delete_conversation(&state.db, &started.conversation.id)?;
        return Err(error);
    }
    db::remember_quick_route(&state.db, &started.conversation);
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

pub(crate) type SendResult = db::AcceptedTurn;

#[tauri::command]
// Tauri maps named IPC arguments at this boundary; state and app are injected.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_chat(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    conversation_id: String,
    operation_id: String,
    content: String,
    retry: bool,
    attachment_ids: Option<Vec<String>>,
    request_modes: Option<Vec<RequestMode>>,
    activity_surface_id: Option<String>,
) -> AppResult<SendResult> {
    let state = state.inner().clone();
    let reservation = operation_reservation(&state, &conversation_id, &operation_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        send_reserved(
            move |event| {
                let _ = app.emit("chat-stream", event);
            },
            &state,
            reservation,
            conversation_id,
            content,
            retry,
            attachment_ids,
            request_modes,
            activity_surface_id,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

fn operation_reservation(state: &AppState, id: &str, operation_id: &str) -> AppResult<Reservation> {
    let initial = db::get_conversation(&state.db, id)?;
    Reservation::claim(
        &state.generations,
        id,
        initial.assistant_id.as_deref(),
        operation_id,
    )
}

#[cfg(test)]
fn conversation_reservation(state: &AppState, id: &str) -> AppResult<Reservation> {
    let operation = state.generations.lock().unwrap().begin_operation()?;
    operation_reservation(state, id, &operation)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn send_prepared(
    emit: impl Fn(StreamEvent) + Send + Sync + 'static,
    state: &AppState,
    conversation_id: String,
    content: String,
    retry: bool,
    attachment_ids: Option<Vec<String>>,
    request_modes: Option<Vec<RequestMode>>,
    activity_surface_id: Option<String>,
) -> AppResult<SendResult> {
    let reservation = conversation_reservation(state, &conversation_id)?;
    send_reserved(
        emit,
        state,
        reservation,
        conversation_id,
        content,
        retry,
        attachment_ids,
        request_modes,
        activity_surface_id,
    )
}

#[allow(clippy::too_many_arguments)]
fn send_reserved(
    emit: impl Fn(StreamEvent) + Send + Sync + 'static,
    state: &AppState,
    reservation: Reservation,
    conversation_id: String,
    content: String,
    retry: bool,
    attachment_ids: Option<Vec<String>>,
    request_modes: Option<Vec<RequestMode>>,
    activity_surface_id: Option<String>,
) -> AppResult<SendResult> {
    reservation.check_cancelled()?;
    // Deletion may have completed between the initial identity lookup and the
    // reservation. Reload under reservation rather than using a stale snapshot.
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
    let model = request_model(state, &conversation)?;
    let ids = attachment_ids.unwrap_or_default();
    let modes = checked_modes(request_modes.unwrap_or_default())?;
    let study_response = activity_surface_id.is_some();
    if retry && (!modes.is_empty() || study_response) {
        return Err("Retry uses the saved turn's request modes.".into());
    }
    if let Some(surface) = activity_surface_id.as_deref() {
        db::validate_activity_source(&state.db, &conversation_id, surface)?;
        if modes != [RequestMode::Study] || content.len() > 17 * 1024 || !ids.is_empty() {
            return Err("Invalid learning activity response.".into());
        }
    }
    if retry && !ids.is_empty() {
        return Err("Retry uses the persisted message attachments".into());
    }
    let mut history = db::generation_history(&state.db, &conversation_id)?;
    let expected_head = history.last().map(|message| message.id.clone());
    reservation.check_cancelled()?;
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
            staged_inputs(state, &ids)?,
        ));
        let draft = history.last_mut().expect("new user turn");
        draft.request_modes = modes.clone();
        draft.study_response = study_response;
    }
    // All preflight checks happen before any new row or paid request exists.
    let body = prepare_request(
        state,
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
            .any(|attachment| matches!(attachment.kind.as_str(), "image" | "pdf"));
    let policy = RequestPolicy::from_modes(
        &history
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .expect("preflight user")
            .request_modes,
    );
    let tools = state.tools.select(&policy.tools())?;
    #[cfg(test)]
    preparation_barrier();
    reservation.activate()?;
    let accepted = db::accept_generation_turn(
        &state.db,
        &conversation,
        (!retry).then_some(db::NewUserTurn {
            content: &content,
            attachment_ids: &ids,
            modes: &modes,
            study_response,
        }),
        expected_head.as_deref(),
        || reservation.check_cancelled(),
    )?;
    let db::AcceptedTurn {
        user,
        assistant: placeholder,
    } = accepted;
    let rx = reservation.cancel.clone();
    let database = state.db.clone();
    let client = state.client.clone();
    let permitted_attachment_ids = history
        .iter()
        .flat_map(|m| m.attachments.iter().map(|a| a.id.clone()))
        .collect();
    let message_id = placeholder.id.clone();
    let event_conversation_id = conversation_id.clone();
    let provider_id = conversation.provider_id.clone();
    tauri::async_runtime::spawn(async move {
        let mut partial = String::new();
        let emit_delta = |delta: String, partial: &mut String| {
            partial.push_str(&delta);
            emit(StreamEvent {
                conversation_id: event_conversation_id.clone(),
                message_id: message_id.clone(),
                delta,
                done: false,
                error: None,
                web_status: None,
            });
        };
        let emit_web_status = |status: String| {
            emit(StreamEvent {
                conversation_id: event_conversation_id.clone(),
                message_id: message_id.clone(),
                delta: String::new(),
                done: false,
                error: None,
                web_status: Some(status),
            });
        };
        let mut session = providers::HttpSession {
            client,
            key,
            provider_id: provider_id.clone(),
            context_limit: model.as_ref().and_then(|m| m.context_length).map(|limit| {
                if provider_id == "openai" && conversation.web_mode == "auto" {
                    limit.min(128_000)
                } else {
                    limit
                }
            }),
            body,
            #[cfg(test)]
            base: None,
        };
        let mut delta = |text| emit_delta(text, &mut partial);
        let mut web_status = emit_web_status;
        let done = crate::orchestration::run(
            &mut session,
            &tools,
            &database,
            crate::tools::ToolContext {
                conversation_id: event_conversation_id.clone(),
                message_id: message_id.clone(),
                run_id: None,
                permitted_attachment_ids,
                cancel: rx,
            },
            &provider_id,
            if rich_router_input {
                None
            } else {
                model.as_ref()
            },
            &mut delta,
            &mut web_status,
        )
        .await;
        let crate::orchestration::LogicalCompletion {
            completion: done,
            provider_state,
            accounting,
        } = done;
        let mut done = done;
        let mut error = done.error.clone();
        if done.error.is_none() && done.content.trim().is_empty() {
            done.error = Some("The provider returned no assistant answer. Any recorded usage and web activity remain available in Usage.".into());
            error = done.error.clone();
        }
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
                cost_usd: match (accounting.reported_cost_usd, accounting.estimated_cost_usd) {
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
        emit(StreamEvent {
            conversation_id: event_conversation_id.clone(),
            message_id,
            delta: String::new(),
            done: true,
            error,
            web_status: None,
        });
        drop(reservation);
    });
    Ok(SendResult {
        user,
        assistant: placeholder,
    })
}

#[tauri::command]
pub(crate) fn begin_chat_operation(state: State<'_, AppState>) -> AppResult<String> {
    state
        .generations
        .lock()
        .map_err(|_| "Generation state failed")?
        .begin_operation()
}

#[tauri::command]
pub(crate) fn release_chat_operation(
    state: State<'_, AppState>,
    operation_id: String,
) -> AppResult<()> {
    state
        .generations
        .lock()
        .map_err(|_| "Generation state failed")?
        .release_operation(&operation_id);
    Ok(())
}

#[tauri::command]
pub(crate) fn stop_chat(
    state: State<'_, AppState>,
    conversation_id: String,
    operation_id: String,
) -> AppResult<()> {
    state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?
        .stop_operation(&conversation_id, &operation_id);
    Ok(())
}

#[cfg(test)]
thread_local! {
    static PREPARATION_BARRIER: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
fn preparation_barrier() {
    PREPARATION_BARRIER.with(|hook| {
        if let Some(block) = hook.borrow_mut().take() {
            block();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generation::Generations;
    use std::sync::{Arc, Mutex};

    fn lifecycle_state() -> (AppState, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("personal-chat-lifecycle-{}", db::new_id()));
        let state = AppState {
            tools: Arc::new(crate::tools::ToolRegistry::new(vec![]).unwrap()),
            db: Arc::new(db::open(&root.join("test.sqlite3")).unwrap()),
            attachments: attachments::Store::new(root.join("attachments")).unwrap(),
            client: reqwest::Client::new(),
            generations: Arc::new(Mutex::new(Generations::default())),
        };
        db::set_setting(&state.db, "openai_api_key", "offline-fixture").unwrap();
        (state, root)
    }

    fn pending_input() -> db::StartChatInput {
        db::StartChatInput {
            assistant_id: None,
            folder_id: None,
            provider_id: "openai".into(),
            model_id: "gpt-6.1-sol".into(),
            generation_settings: serde_json::json!({}),
            web_mode: "off".into(),
        }
    }

    #[test]
    fn stop_overtaking_native_reservation_prevents_turn_acceptance() {
        let (state, root) = lifecycle_state();
        let chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        // Tripwire before worker spawn: even a broken cancellation path cannot
        // dispatch to a live endpoint in this regression.
        db::with_db(&state.db, |c| c.execute_batch("CREATE TRIGGER no_provider_dispatch BEFORE INSERT ON messages WHEN NEW.role='assistant' BEGIN SELECT RAISE(ABORT, 'provider dispatch tripwire'); END;")).unwrap();
        let worker_state = state.clone();
        let id = chat.id.clone();
        let operation = state.generations.lock().unwrap().begin_operation().unwrap();
        let worker_operation = operation.clone();
        let (initiated, waiting) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            initiated.send(()).unwrap();
            blocked.recv().unwrap();
            let reservation = operation_reservation(&worker_state, &id, &worker_operation)?;
            send_reserved(
                |_| panic!("cancelled send dispatched"),
                &worker_state,
                reservation,
                id,
                "question".into(),
                false,
                None,
                None,
                None,
            )
        });
        waiting.recv().unwrap();
        state
            .generations
            .lock()
            .unwrap()
            .stop_operation(&chat.id, &operation);
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
        assert!(db::list_messages(&state.db, &chat.id).unwrap().is_empty());
        let next = state.generations.lock().unwrap().begin_operation().unwrap();
        // Even a late duplicate Stop cannot touch the subsequent operation.
        state
            .generations
            .lock()
            .unwrap()
            .stop_operation(&chat.id, &operation);
        let reservation = operation_reservation(&state, &chat.id, &next).unwrap();
        assert!(reservation.check_cancelled().is_ok());
        let result = send_reserved(
            |_| panic!("tripwire must prevent provider dispatch"),
            &state,
            reservation,
            chat.id.clone(),
            "again".into(),
            false,
            None,
            None,
            None,
        );
        assert_eq!(result.err().as_deref(), Some("provider dispatch tripwire"));
        assert!(Reservation::new(&state.generations, &chat.id, None).is_ok());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Install on the worker thread only; unrelated tests and sends cannot see it.
    fn block_preparation(
        ready: std::sync::mpsc::Sender<()>,
        release: std::sync::mpsc::Receiver<()>,
    ) {
        PREPARATION_BARRIER.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                ready.send(()).unwrap();
                release.recv().unwrap();
            }))
        });
    }

    #[test]
    fn generation_cancellation_during_persisted_preparation_leaves_no_turn_and_allows_resend() {
        let (state, root) = lifecycle_state();
        let chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        let worker_state = state.clone();
        let id = chat.id.clone();
        let (ready, prepared) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            block_preparation(ready, blocked);
            send_prepared(
                |_| panic!("cancelled preparation emitted provider events"),
                &worker_state,
                id,
                "question".into(),
                false,
                None,
                None,
                None,
            )
        });
        prepared.recv().unwrap();
        assert!(super::super::conversations::branch_prepared(
            &state,
            &chat.id,
            "branch-point",
            None
        )
        .err()
        .unwrap()
        .contains("already generating"));
        state.generations.lock().unwrap().stop(&chat.id);
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
        assert!(db::list_messages(&state.db, &chat.id).unwrap().is_empty());
        assert!(Reservation::new(&state.generations, &chat.id, None).is_ok());
        // A normal resend reaches acceptance; force its final insert to fail so
        // this test never dispatches a real provider request.
        db::with_db(&state.db, |c| c.execute_batch("CREATE TRIGGER reject_placeholder BEFORE INSERT ON messages WHEN NEW.role='assistant' BEGIN SELECT RAISE(ABORT, 'resend reached acceptance'); END;")).unwrap();
        assert!(send_prepared(
            |_| panic!("offline test"),
            &state,
            chat.id,
            "again".into(),
            false,
            None,
            None,
            None
        )
        .err()
        .unwrap()
        .contains("resend reached acceptance"));
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pending_preparation_stop_uses_frontend_identity_and_allows_another_start() {
        let (state, root) = lifecycle_state();
        let id = format!("pending:{}", db::new_id());
        let worker_state = state.clone();
        let worker_id = id.clone();
        let (ready, prepared) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let reservation = pending_reservation(&worker_state, &worker_id, None).unwrap();
            block_preparation(ready, blocked);
            start_prepared(
                &worker_state,
                reservation,
                pending_input(),
                "question".into(),
                None,
                None,
            )
        });
        prepared.recv().unwrap();
        state.generations.lock().unwrap().stop(&id);
        release.send(()).unwrap();
        assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
        assert!(db::list_conversations(&state.db).unwrap().is_empty());
        let next = pending_reservation(&state, &id, None).unwrap();
        let started =
            start_prepared(&state, next, pending_input(), "again".into(), None, None).unwrap();
        assert_ne!(started.conversation.id, id);
        assert!(!started.conversation.id.starts_with("pending:"));
        assert!(pending_reservation(&state, &started.conversation.id, None).is_err());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn pending_preparation_discard_waits_for_cancellation_without_persisting_a_conversation()
    {
        let (state, root) = lifecycle_state();
        let id = format!("pending:{}", db::new_id());
        let worker_id = id.clone();
        let worker_state = state.clone();
        let (ready, prepared) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let reservation = pending_reservation(&worker_state, &worker_id, None).unwrap();
            block_preparation(ready, blocked);
            start_prepared(
                &worker_state,
                reservation,
                pending_input(),
                "question".into(),
                None,
                None,
            )
        });
        prepared.recv().unwrap();
        let mut discard = Box::pin(crate::generation::delete_after_cancellation(
            &state,
            std::slice::from_ref(&id),
            || db::delete_conversation(&state.db, &id),
        ));
        assert!(futures_util::poll!(discard.as_mut()).is_pending());
        assert!(pending_reservation(&state, &id, None).is_err());
        release.send(()).unwrap();
        discard.await.unwrap();
        assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
        assert!(db::list_conversations(&state.db).unwrap().is_empty());
        assert!(pending_reservation(&state, &id, None).is_ok());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn generation_cancellation_then_delete_waits_for_preparation_and_releases_reservation() {
        let (state, root) = lifecycle_state();
        let chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        let worker_state = state.clone();
        let id = chat.id.clone();
        let (ready, prepared) = std::sync::mpsc::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            block_preparation(ready, blocked);
            send_prepared(
                |_| panic!("deleted preparation emitted provider events"),
                &worker_state,
                id,
                "question".into(),
                false,
                None,
                None,
                None,
            )
        });
        prepared.recv().unwrap();
        state.generations.lock().unwrap().stop(&chat.id);
        let mut deletion = Box::pin(crate::generation::delete_after_cancellation(
            &state,
            std::slice::from_ref(&chat.id),
            || db::delete_conversation(&state.db, &chat.id),
        ));
        assert!(futures_util::poll!(deletion.as_mut()).is_pending());
        release.send(()).unwrap();
        deletion.await.unwrap();
        assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
        assert!(db::list_conversations(&state.db).unwrap().is_empty());
        assert!(Reservation::new(&state.generations, &chat.id, None).is_ok());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn assistant_deletion_cancels_pending_preparation_with_both_chat_policies() {
        for remove_chats in [false, true] {
            let (state, root) = lifecycle_state();
            let assistant = db::save_assistant(
                &state.db,
                db::AssistantInput {
                    id: None,
                    name: "Tutor".into(),
                    description: String::new(),
                    avatar: String::new(),
                    instructions: String::new(),
                    provider_id: "openai".into(),
                    model_id: "gpt-6.1-sol".into(),
                    generation_settings: serde_json::json!({}),
                },
            )
            .unwrap();
            let saved = db::create_conversation(&state.db, Some(&assistant.id), None).unwrap();
            let mut input = pending_input();
            input.assistant_id = Some(assistant.id.clone());
            let id = format!("pending:{}", db::new_id());
            let worker_state = state.clone();
            let worker_id = id.clone();
            let (ready, prepared) = std::sync::mpsc::channel();
            let (release, blocked) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                let reservation =
                    pending_reservation(&worker_state, &worker_id, input.assistant_id.as_deref())
                        .unwrap();
                block_preparation(ready, blocked);
                start_prepared(
                    &worker_state,
                    reservation,
                    input,
                    "question".into(),
                    None,
                    None,
                )
            });
            prepared.recv().unwrap();
            let mut deletion = Box::pin(crate::generation::delete_assistant_after_cancellation(
                &state,
                &assistant.id,
                || {
                    if remove_chats {
                        db::delete_assistant_with_conversations(&state.db, &assistant.id)
                    } else {
                        db::delete_assistant(&state.db, &assistant.id)
                    }
                },
            ));
            assert!(futures_util::poll!(deletion.as_mut()).is_pending());
            assert!(pending_reservation(
                &state,
                &format!("pending:{}", db::new_id()),
                Some(&assistant.id)
            )
            .is_err());
            release.send(()).unwrap();
            deletion.await.unwrap();
            assert_eq!(worker.join().unwrap().err().as_deref(), Some("Cancelled"));
            let chats = db::list_conversations(&state.db).unwrap();
            if remove_chats {
                assert!(chats.is_empty());
            } else {
                assert_eq!(chats.len(), 1);
                assert_eq!(chats[0].id, saved.id);
                assert!(chats[0].assistant_id.is_none());
            }
            assert!(pending_reservation(&state, &id, None).is_ok());
            drop(state);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn turn_acceptance_rolls_back_user_metadata_attachments_and_title_if_placeholder_fails() {
        let (mut state, root) = lifecycle_state();
        state.tools = Arc::new(crate::surface_tools::registry(state.db.clone()).unwrap());
        let chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        let id = state.attachments.begin("notes.txt".into(), 5).unwrap();
        state.attachments.append(&id, b"exact").unwrap();
        state.attachments.finish(&state.db, &id).unwrap();
        db::with_db(&state.db, |c| c.execute_batch(
            "CREATE TRIGGER reject_placeholder BEFORE INSERT ON messages WHEN NEW.role='assistant' BEGIN SELECT RAISE(ABORT, 'fixture placeholder failure'); END;"
        )).unwrap();
        let result = send_prepared(
            |_| panic!("failed acceptance must not execute a provider"),
            &state,
            chat.id.clone(),
            "First question".into(),
            false,
            Some(vec![id.clone()]),
            Some(vec![RequestMode::Visual]),
            None,
        );
        assert!(result
            .err()
            .unwrap()
            .contains("fixture placeholder failure"));
        assert!(db::list_messages(&state.db, &chat.id).unwrap().is_empty());
        assert_eq!(
            db::get_conversation(&state.db, &chat.id).unwrap().title,
            chat.title
        );
        assert!(attachments::get(&state.db, &id).unwrap().staged);
        assert_eq!(
            db::get_conversation(&state.db, &chat.id)
                .unwrap()
                .updated_at,
            chat.updated_at
        );
        db::with_db(&state.db, |c| {
            for table in ["message_request_modes", "message_attachments"] {
                assert_eq!(
                    c.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                        .get::<_, i64>(0))?,
                    0
                );
            }
            Ok(())
        })
        .unwrap();
        assert!(Reservation::new(&state.generations, &chat.id, None).is_ok());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn route_preference_failure_does_not_misreport_pending_creation() {
        let (state, root) = lifecycle_state();
        db::with_db(&state.db, |c| c.execute_batch(
            "CREATE TRIGGER reject_route BEFORE INSERT ON settings WHEN NEW.key='quick_chat_route' BEGIN SELECT RAISE(ABORT, 'fixture route failure'); END;"
        )).unwrap();
        let result = start_prepared(
            &state,
            pending_reservation(&state, &format!("pending:{}", db::new_id()), None).unwrap(),
            db::StartChatInput {
                assistant_id: None,
                folder_id: None,
                provider_id: "openai".into(),
                model_id: "gpt-6.1-sol".into(),
                generation_settings: serde_json::json!({}),
                web_mode: "off".into(),
            },
            "question".into(),
            None,
            None,
        );
        assert!(
            result.is_ok(),
            "a derived preference must not reject a saved conversation"
        );
        assert_eq!(db::list_conversations(&state.db).unwrap().len(), 1);
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_send_and_retry_preflight_release_reservation_without_placeholder_or_request() {
        let (state, root) = lifecycle_state();
        let conversation =
            db::create_conversation(&state.db, None, Some(("openai", "fixture"))).unwrap();
        // No user message to retry; a normal send with invalid modes; invalid
        // staged attachment; unsupported model for Study; each exercises the
        // production send path before the provider worker can exist.
        for (retry, ids, modes) in [
            (true, vec![], vec![]),
            (false, vec![], vec![RequestMode::Study, RequestMode::Study]),
            (false, vec!["missing".into()], vec![]),
            (false, vec![], vec![RequestMode::Study]),
        ] {
            assert!(send_prepared(
                |_| panic!("preflight emitted an event"),
                &state,
                conversation.id.clone(),
                "question".into(),
                retry,
                Some(ids),
                Some(modes),
                None
            )
            .is_err());
            assert!(db::list_messages(&state.db, &conversation.id)
                .unwrap()
                .is_empty());
            assert!(Reservation::new(&state.generations, &conversation.id, None).is_ok());
        }
        // History preparation fails on a persisted file integrity error too.
        let id = state.attachments.begin("old.txt".into(), 5).unwrap();
        state.attachments.append(&id, b"exact").unwrap();
        state.attachments.finish(&state.db, &id).unwrap();
        db::insert_user_message(
            &state.db,
            &conversation.id,
            "original",
            std::slice::from_ref(&id),
        )
        .unwrap();
        std::fs::write(root.join("attachments").join(&id), b"wrong").unwrap();
        for retry in [false, true] {
            let error = send_prepared(
                |_| panic!("preflight emitted an event"),
                &state,
                conversation.id.clone(),
                "next".into(),
                retry,
                None,
                None,
                None,
            )
            .err()
            .unwrap();
            assert!(error.contains("integrity"), "{error}");
            assert_eq!(
                db::list_messages(&state.db, &conversation.id)
                    .unwrap()
                    .len(),
                1
            );
            assert!(Reservation::new(&state.generations, &conversation.id, None).is_ok());
        }
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_pending_start_preflight_leaves_no_conversation_or_assistant_reservation() {
        let (state, root) = lifecycle_state();
        let input = db::StartChatInput {
            assistant_id: None,
            folder_id: None,
            provider_id: "openai".into(),
            model_id: "fixture".into(),
            generation_settings: serde_json::json!({}),
            web_mode: "off".into(),
        };
        assert!(start_prepared(
            &state,
            pending_reservation(&state, &format!("pending:{}", db::new_id()), None).unwrap(),
            input,
            "question".into(),
            Some(vec!["missing".into()]),
            None
        )
        .is_err());
        assert!(db::list_conversations(&state.db).unwrap().is_empty());
        // An unrelated start is not obstructed by a stale failed reservation.
        let input = db::StartChatInput {
            assistant_id: None,
            folder_id: None,
            provider_id: "openai".into(),
            model_id: "fixture".into(),
            generation_settings: serde_json::json!({}),
            web_mode: "off".into(),
        };
        assert!(start_prepared(
            &state,
            pending_reservation(&state, &format!("pending:{}", db::new_id()), None).unwrap(),
            input,
            "question".into(),
            None,
            None
        )
        .is_ok());
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unloaded_ui_history_still_replays_attachments_web_and_reasoning_to_providers() {
        let root =
            std::env::temp_dir().join(format!("personal-chat-paged-context-{}", db::new_id()));
        std::fs::create_dir_all(&root).unwrap();
        {
            let state = AppState {
                tools: std::sync::Arc::new(
                    crate::tools::ToolRegistry::new(vec![]).expect("valid empty tool registry"),
                ),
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
            let mut history = db::generation_history(&state.db, &start.conversation.id).unwrap();
            assert_eq!(history.len(), 1000);
            assert!(history[1].web.is_none()); // UI-only provenance is not hydrated.
            assert!(history[1]
                .provider_state
                .as_ref()
                .unwrap()
                .contains("opaque-history"));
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
            let mut reference = db::list_messages(&state.db, &start.conversation.id).unwrap();
            let expected = prepare_request(
                &state,
                &start.conversation,
                &mut reference,
                model.as_ref(),
                None,
                "Current instructions",
            )
            .unwrap();
            assert_eq!(
                request, expected,
                "lean history must preserve the complete rich request"
            );
            let body = request.to_string();
            assert!(body.contains("Original question outside the UI window"));
            assert!(body.contains("Exact historical attachment"));
            assert!(body.contains("data:image/png;base64,"));
            assert!(body.contains("data:application/pdf;base64,"));
            let reasoning: Vec<_> = request["input"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["type"] == "reasoning")
                .collect();
            assert_eq!(
                reasoning,
                vec![
                    &serde_json::json!({"type":"reasoning","id":"old-reasoning","encrypted_content":"opaque-history","summary":[]})
                ]
            );
            assert!(body.contains("final_answer"));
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
                tools: std::sync::Arc::new(
                    crate::tools::ToolRegistry::new(vec![]).expect("valid empty tool registry"),
                ),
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
            db::save_settings(
                &state.db,
                "",
                None,
                None,
                None,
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
    #[test]
    fn function_preflight_requires_verified_support_and_composes_hosted_tools() {
        let root =
            std::env::temp_dir().join(format!("personal-chat-tool-preflight-{}", db::new_id()));
        let database = Arc::new(db::open(&root.join("test.sqlite3")).unwrap());
        let state = AppState {
            tools: Arc::new(crate::surface_tools::registry(database.clone()).unwrap()),
            db: database,
            attachments: attachments::Store::new(root.join("attachments")).unwrap(),
            client: reqwest::Client::new(),
            generations: Arc::new(Mutex::new(Generations::default())),
        };
        let mut chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        let mut model = request_model(&state, &chat).unwrap().unwrap();
        let mut history = vec![db::draft_message(&chat.id, "Hello", vec![])];
        history[0].request_modes = vec![RequestMode::Visual];
        for support in [serde_json::Value::Null, serde_json::json!(false)] {
            model.metadata["tools"]["supportsFunctions"] = support;
            assert!(
                prepare_request(&state, &chat, &mut history, Some(&model), None, "")
                    .unwrap_err()
                    .contains("verified tool support")
            );
        }
        model = request_model(&state, &chat).unwrap().unwrap();
        chat.web_mode = "auto".into();
        let request = prepare_request(&state, &chat, &mut history, Some(&model), None, "").unwrap();
        assert_eq!(request["tools"][0]["type"], "web_search");
        assert_eq!(request["tools"][1]["type"], "function");
        assert_eq!(request["tools"][1]["strict"], true);
        assert_eq!(request["store"], false);
        chat.provider_id = "openrouter".into();
        chat.model_id = "fixture".into();
        model.provider_id = "openrouter".into();
        model.id = "fixture".into();
        model.supported_parameters = vec!["tools".into()];
        openrouter::annotate_model(&mut model);
        let request = prepare_request(&state, &chat, &mut history, Some(&model), None, "").unwrap();
        assert_eq!(request["tools"][0]["type"], "openrouter:web_search");
        assert_eq!(request["tools"][1]["type"], "openrouter:web_fetch");
        assert_eq!(request["tools"][2]["type"], "function");
        model.context_length = Some(1025);
        assert!(
            prepare_request(&state, &chat, &mut history, Some(&model), None, "")
                .unwrap_err()
                .contains("no content was truncated")
        );
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn request_policy_composes_exact_provider_tools_and_activity_replies_keep_web_off() {
        let root = std::env::temp_dir().join(format!("personal-chat-policy-{}", db::new_id()));
        let database = Arc::new(db::open(&root.join("test.sqlite3")).unwrap());
        let state = AppState {
            tools: Arc::new(crate::surface_tools::registry(database.clone()).unwrap()),
            db: database,
            attachments: attachments::Store::new(root.join("attachments")).unwrap(),
            client: reqwest::Client::new(),
            generations: Arc::new(Mutex::new(Generations::default())),
        };
        let mut chat =
            db::create_conversation(&state.db, None, Some(("openai", "gpt-6.1-sol"))).unwrap();
        let direct = request_model(&state, &chat).unwrap().unwrap();
        for provider in ["openai", "openrouter"] {
            chat.provider_id = provider.into();
            let mut model = direct.clone();
            model.provider_id = provider.into();
            model.supported_parameters = vec!["tools".into()];
            if provider == "openrouter" {
                openrouter::annotate_model(&mut model);
            }
            for (modes, web) in [
                (vec![], false),
                (vec![RequestMode::Visual], false),
                (vec![RequestMode::Study], false),
                (vec![RequestMode::Study, RequestMode::Visual], false),
                (vec![RequestMode::Study, RequestMode::Visual], true),
            ] {
                chat.web_mode = if web { "auto" } else { "off" }.into();
                let mut history = vec![db::draft_message(&chat.id, "Question", vec![])];
                history[0].request_modes = modes.clone();
                let body = prepare_request(
                    &state,
                    &chat,
                    &mut history,
                    Some(&model),
                    None,
                    "Keep personal instructions",
                )
                .unwrap();
                let functions: Vec<_> = body["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| t["type"] == "function")
                    .map(|t| {
                        if provider == "openai" {
                            t["name"].as_str().unwrap()
                        } else {
                            t["function"]["name"].as_str().unwrap()
                        }
                    })
                    .collect();
                let mut expected = RequestPolicy::from_modes(&modes).tools();
                expected.sort();
                assert_eq!(functions, expected);
                let hosted = body["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| t["type"] != "function")
                    .count();
                assert_eq!(
                    hosted,
                    if web {
                        if provider == "openai" {
                            1
                        } else {
                            2
                        }
                    } else {
                        0
                    }
                );
                let serialised = body.to_string();
                assert!(serialised.contains("Keep personal instructions"));
                assert_eq!(
                    serialised.contains("Study mode:"),
                    modes.contains(&RequestMode::Study)
                );
                assert_eq!(
                    serialised.contains("Visual mode:"),
                    modes.contains(&RequestMode::Visual)
                );
                if web {
                    history[0].request_modes = vec![RequestMode::Study];
                    history[0].study_response = true;
                    let reply =
                        prepare_request(&state, &chat, &mut history, Some(&model), None, "")
                            .unwrap();
                    assert!(reply["tools"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|t| t["type"] == "function"));
                    assert_eq!(chat.web_mode, "auto");
                }
                // Historical invocation metadata never turns the next request's modes on.
                history.push(db::draft_message(&chat.id, "Ordinary next turn", vec![]));
                chat.web_mode = "off".into();
                let ordinary =
                    prepare_request(&state, &chat, &mut history, Some(&model), None, "").unwrap();
                assert!(ordinary.get("tools").is_none());
            }
        }
        drop(state);
        std::fs::remove_dir_all(root).unwrap();
    }
}
