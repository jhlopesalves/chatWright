//! Offline logical-turn regressions, including real HTTP/SSE adapter fixtures.
use crate::{
    db,
    orchestration::{self, ProviderSession, TurnFuture},
    providers::{
        self,
        shared::{Completion, ProviderTurn},
    },
    tools::{self, ToolCall, ToolContext, ToolRegistry, ToolResult, ToolRunStatus},
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
};
use tokio::sync::watch;
struct Fixture {
    root: std::path::PathBuf,
    db: Arc<db::Db>,
    chat: db::Conversation,
    message: db::Message,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("personal-chat-tool-loop-{}", db::new_id()));
        let database = db::open(&root.join("test.sqlite3")).unwrap();
        let chat = db::create_conversation(&database, None, Some(("openai", "gpt-4o"))).unwrap();
        let message = db::insert_message(
            &database,
            &chat.id,
            "assistant",
            "",
            "partial",
            Some("openai"),
            Some("gpt-4o"),
        )
        .unwrap();
        Self {
            root,
            db: Arc::new(database),
            chat,
            message,
        }
    }
    fn context(&self, cancel: watch::Receiver<bool>) -> ToolContext {
        ToolContext {
            conversation_id: self.chat.id.clone(),
            message_id: self.message.id.clone(),
            run_id: None,
            permitted_attachment_ids: vec![],
            cancel,
        }
    }
    fn runs(&self) -> Vec<tools::ToolRun> {
        db::list_messages(&self.db, &self.chat.id)
            .unwrap()
            .last()
            .unwrap()
            .tool_runs
            .clone()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn call(id: usize, text: &str) -> ToolCall {
    ToolCall::parse(
        format!("call{id}"),
        "test_echo".into(),
        &json!({"text":text}).to_string(),
    )
    .unwrap()
}
fn turn(calls: Vec<ToolCall>, text: &str, id: &str) -> ProviderTurn {
    ProviderTurn::fixture(
        Completion {
            content: text.into(),
            request_id: Some(id.into()),
            prompt_tokens: Some(10),
            completion_tokens: Some(3),
            cached_input_tokens: Some(1),
            cache_write_input_tokens: Some(0),
            reasoning_tokens: Some(2),
            total_tokens: Some(13),
            cost: Some(0.02),
            ..Default::default()
        },
        calls,
    )
}
struct MockSession {
    turns: VecDeque<Result<ProviderTurn, String>>,
    requests: usize,
    results: Vec<ToolResult>,
    stop_before_next: Option<watch::Sender<bool>>,
}
impl MockSession {
    fn new(turns: Vec<ProviderTurn>) -> Self {
        Self {
            turns: turns.into_iter().map(Ok).collect(),
            requests: 0,
            results: vec![],
            stop_before_next: None,
        }
    }
}
impl ProviderSession for MockSession {
    fn turn<'a>(
        &'a mut self,
        _: watch::Receiver<bool>,
        delta: &'a mut (dyn FnMut(String) + Send),
        _: &'a mut (dyn FnMut(String) + Send),
    ) -> TurnFuture<'a> {
        Box::pin(async move {
            self.requests += 1;
            let turn = self
                .turns
                .pop_front()
                .expect("unexpected extra paid request")?;
            delta(turn.content.clone());
            Ok((turn, Some("stable-final-state".into())))
        })
    }
    fn continue_with_tools(
        &mut self,
        _: &ProviderTurn,
        results: &[ToolResult],
    ) -> Result<(), String> {
        self.results.extend_from_slice(results);
        if let Some(tx) = &self.stop_before_next {
            tx.send(true).unwrap();
        }
        Ok(())
    }
    fn preflight(&self) -> Result<(), String> {
        Ok(())
    }
}
#[tokio::test]
async fn multiple_sequential_calls_iterations_accounting_and_final_only_visibility() {
    let f = Fixture::new();
    let (_tx, rx) = watch::channel(false);
    let mut session = MockSession::new(vec![
        turn(
            vec![call(1, "first"), call(2, "second")],
            "Hidden preamble",
            "request1",
        ),
        turn(vec![call(3, "third")], "Hidden again", "request2"),
        turn(vec![], "Visible final", "request3"),
    ]);
    let mut visible = String::new();
    let done = orchestration::run(
        &mut session,
        &tools::testing::registry(),
        &f.db,
        f.context(rx),
        "openrouter",
        None,
        &mut |d| visible.push_str(&d),
        &mut |_| {},
    )
    .await;
    assert_eq!(visible, "Visible final");
    assert_eq!(done.completion.content, visible);
    assert!(done.completion.error.is_none());
    assert_eq!(done.provider_state.as_deref(), Some("stable-final-state"));
    assert_eq!(session.requests, 3);
    assert_eq!(
        session
            .results
            .iter()
            .map(|r| r.output["echo"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["first", "second", "third"]
    );
    assert_eq!(done.completion.prompt_tokens, Some(30));
    assert_eq!(done.completion.completion_tokens, Some(9));
    assert_eq!(done.completion.reasoning_tokens, Some(6));
    assert_eq!(done.completion.cached_input_tokens, Some(3));
    assert_eq!(done.completion.total_tokens, Some(39));
    assert_eq!(done.accounting.reported_cost_usd, Some(0.06));
    assert_eq!(done.completion.request_id.as_deref(), Some("request3"));
    let runs = f.runs();
    assert_eq!(runs.len(), 3);
    assert!(runs.iter().all(|r| r.status == ToolRunStatus::Complete));
    assert_eq!(runs[2].provider_request_id.as_deref(), Some("request2"));
    // Copy stable provenance with new IDs and no new provider consumption.
    db::with_db(&f.db, |c| {
        c.execute(
            "UPDATE messages SET status='complete',content='Visible final' WHERE id=?1",
            [&f.message.id],
        )?;
        Ok(())
    })
    .unwrap();
    let branch = db::branch_conversation(&f.db, &f.chat.id, &f.message.id).unwrap();
    let copied = db::list_messages(&f.db, &branch.id).unwrap();
    assert_eq!(copied[0].tool_runs.len(), 3);
    assert_ne!(copied[0].tool_runs[0].id, runs[0].id);
    assert_eq!(copied[0].tool_runs[0].call_id, runs[0].call_id);
    assert!(copied[0].history_copy);
    for body in [
        providers::openai::build_request(&branch, None, "", &copied),
        providers::openrouter::build_request(&branch, None, "", &copied, None),
    ] {
        let wire = body.to_string();
        assert!(!wire.contains("test_echo"));
        assert!(!wire.contains("call1"));
    }

    db::delete_conversation(&f.db, &f.chat.id).unwrap();
    assert_eq!(
        db::list_messages(&f.db, &branch.id).unwrap()[0]
            .tool_runs
            .len(),
        3
    );
    db::delete_conversation(&f.db, &branch.id).unwrap();
    assert_eq!(
        db::with_db(&f.db, |c| c.query_row(
            "SELECT count(*) FROM message_tool_runs",
            [],
            |r| r.get::<_, i64>(0)
        ))
        .unwrap(),
        0
    );
    assert_eq!(
        db::with_db(&f.db, |c| c.query_row(
            "SELECT count(*) FROM pragma_foreign_key_check",
            [],
            |r| r.get::<_, i64>(0)
        ))
        .unwrap(),
        0
    );
}
#[tokio::test]
async fn limits_repetition_unknown_and_malformed_calls_are_bounded() {
    for mode in [
        "repeat",
        "iterations",
        "total",
        "per-turn",
        "unknown",
        "malformed",
    ] {
        let f = Fixture::new();
        let (_tx, rx) = watch::channel(false);
        let turns = match mode {
            "repeat" => (0..3)
                .map(|i| turn(vec![call(i, "same")], "hidden", "r"))
                .collect(),
            "iterations" => (0..7)
                .map(|i| turn(vec![call(i, &i.to_string())], "hidden", "r"))
                .collect(),
            "total" => (0..3)
                .map(|i| {
                    turn(
                        (0..4)
                            .map(|j| call(i * 4 + j, &(i * 4 + j).to_string()))
                            .collect(),
                        "hidden",
                        "r",
                    )
                })
                .collect(),
            "per-turn" => vec![turn(
                (0..5).map(|i| call(i, &i.to_string())).collect(),
                "hidden",
                "r",
            )],
            "unknown" => vec![
                turn(
                    vec![ToolCall::parse("c".into(), "unknown".into(), "{}").unwrap()],
                    "hidden",
                    "r",
                ),
                turn(vec![], "final", "final"),
            ],
            _ => vec![
                turn(
                    vec![ToolCall::parse("c".into(), "test_echo".into(), "{bad").unwrap()],
                    "hidden",
                    "r",
                ),
                turn(vec![], "final", "final"),
            ],
        };
        let mut session = MockSession::new(turns);
        let mut visible = String::new();
        let result = orchestration::run(
            &mut session,
            &tools::testing::registry(),
            &f.db,
            f.context(rx),
            "openrouter",
            None,
            &mut |d| visible.push_str(&d),
            &mut |_| {},
        )
        .await;
        if matches!(mode, "unknown" | "malformed") {
            assert!(result.completion.error.is_none());
            assert_eq!(f.runs()[0].status, ToolRunStatus::Failed);
            assert!(session.results[0].is_error);
        } else {
            assert!(result.completion.error.is_some(), "{mode}");
            assert!(visible.is_empty());
            assert!(f.runs().len() <= 8);
            assert!(session.requests <= 7);
        }
    }
}
#[tokio::test]
async fn cancellation_before_execution_during_tool_and_before_continuation_is_persisted() {
    struct Stop(watch::Sender<bool>);
    impl tools::ToolExecutor for Stop {
        fn execute<'a>(&'a self, _: &'a Value, _: &'a ToolContext) -> tools::ToolFuture<'a> {
            Box::pin(async move {
                self.0.send(true).unwrap();
                Ok(json!({"stopped":true}))
            })
        }
    }
    for phase in ["before", "during", "after"] {
        let f = Fixture::new();
        let (tx, rx) = watch::channel(phase == "before");
        let mut session = MockSession::new(vec![turn(
            vec![call(1, "one"), call(2, "two")],
            "hidden",
            "r",
        )]);
        if phase == "after" {
            session.stop_before_next = Some(tx.clone());
            session.turns[0] = Ok(turn(vec![call(1, "one")], "hidden", "r"));
        }
        let registry = if phase == "during" {
            ToolRegistry::new(vec![(
                tools::testing::definition(),
                Arc::new(Stop(tx.clone())),
            )])
            .unwrap()
        } else {
            tools::testing::registry()
        };
        let done = orchestration::run(
            &mut session,
            &registry,
            &f.db,
            f.context(rx),
            "openrouter",
            None,
            &mut |_| panic!("intermediate text leaked"),
            &mut |_| {},
        )
        .await;
        assert!(done
            .completion
            .error
            .as_deref()
            .unwrap()
            .contains("stopped"));
        assert!(session.requests <= 1);
        assert!(done.provider_state.is_none());
        if phase == "during" {
            assert_eq!(f.runs()[0].status, ToolRunStatus::Cancelled);
            assert!(f.runs()[0].finished_at.is_some());
        }
        if phase == "after" {
            assert_eq!(f.runs()[0].status, ToolRunStatus::Complete);
        }
    }
}
#[tokio::test]
async fn later_transport_failure_preserves_paid_usage_and_successful_tool_provenance() {
    let f = Fixture::new();
    let (_tx, rx) = watch::channel(false);
    let mut session = MockSession::new(vec![turn(vec![call(1, "first")], "hidden", "r")]);
    session.turns.push_back(Err("offline failure".into()));
    let done = orchestration::run(
        &mut session,
        &tools::testing::registry(),
        &f.db,
        f.context(rx),
        "openrouter",
        None,
        &mut |_| {},
        &mut |_| {},
    )
    .await;
    assert_eq!(done.accounting.reported_cost_usd, Some(0.02));
    assert_eq!(done.completion.prompt_tokens, Some(10));
    assert_eq!(
        done.accounting.pricing_snapshot.as_ref().unwrap()["incomplete"],
        true
    );
    assert!(done.provider_state.is_none());
    assert_eq!(f.runs()[0].status, ToolRunStatus::Complete);
}

fn server(streams: Vec<Vec<Value>>, openai: bool) -> (String, std::thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let thread = std::thread::spawn(move || {
        let mut requests = Vec::new();
        for events in streams {
            let start = std::time::Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(
                            start.elapsed().as_secs() < 10,
                            "mock provider received no request"
                        );
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Err(error) => panic!("{error}"),
                }
            };
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let body_start = loop {
                let mut buffer = [0u8; 8192];
                let count = socket.read(&mut buffer).unwrap();
                assert!(count > 0);
                request.extend_from_slice(&buffer[..count]);
                if let Some(index) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    break index + 4;
                }
            };
            let headers = String::from_utf8(request[..body_start].to_vec()).unwrap();
            let length = headers
                .lines()
                .find_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|v| v.trim().parse::<usize>().ok())
                })
                .unwrap();
            while request.len() < body_start + length {
                let mut buffer = [0u8; 8192];
                let n = socket.read(&mut buffer).unwrap();
                assert!(n > 0);
                request.extend_from_slice(&buffer[..n]);
            }
            requests.push(
                serde_json::from_slice::<Value>(&request[body_start..body_start + length]).unwrap(),
            );
            let mut sse = events
                .into_iter()
                .map(|event| format!("data: {event}\r\n\r\n"))
                .collect::<String>();
            if !openai {
                sse.push_str("data: [DONE]\r\n\r\n");
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n").unwrap();
            // Three-byte HTTP chunks split UTF-8 scalars, JSON and SSE framing.
            for bytes in sse.as_bytes().chunks(3) {
                write!(socket, "{:x}\r\n", bytes.len()).unwrap();
                socket.write_all(bytes).unwrap();
                socket.write_all(b"\r\n").unwrap();
            }
            socket.write_all(b"0\r\n\r\n").unwrap();
        }
        requests
    });
    (base, thread)
}
async fn http_loop(openai: bool) {
    let f = Fixture::new();
    let registry = tools::testing::registry();
    let calls = [call(1, "café"), call(2, "second")];
    let streams = if openai {
        let mut initial =
            vec![json!({"type":"response.output_text.delta","delta":"Hidden preamble"})];
        for (index, c) in calls.iter().enumerate() {
            initial.push(json!({"type":"response.output_item.added","output_index":index+2,"item":{"type":"function_call","id":format!("fc{index}"),"call_id":c.id,"name":c.name,"arguments":""}}));
            let raw = c.arguments.to_string();
            let middle = raw.find(':').unwrap() + 1;
            for fragment in [&raw[..middle], &raw[middle..]] {
                initial.push(json!({"type":"response.function_call_arguments.delta","output_index":index+2,"item_id":format!("fc{index}"),"delta":fragment}));
            }
            initial.push(json!({"type":"response.function_call_arguments.done","output_index":index+2,"arguments":raw}));
            initial.push(json!({"type":"response.output_item.done","output_index":index+2,"item":{"type":"function_call","id":format!("fc{index}"),"call_id":c.id,"name":c.name,"arguments":raw}}));
        }
        let mut output = vec![
            json!({"type":"reasoning","id":"r","encrypted_content":"opaque"}),
            json!({"type":"reasoning","id":"summary","summary":[{"type":"summary_text","text":"Bounded summary"}]}),
        ];
        output.extend(calls.iter().enumerate().map(|(index,c)|json!({"type":"function_call","id":format!("fc{index}"),"call_id":c.id,"name":c.name,"arguments":c.arguments.to_string()})));
        initial.push(json!({"type":"response.completed","response":{"id":"request1","status":"completed","model":"gpt-4o","service_tier":"default","usage":{"input_tokens":10,"output_tokens":3,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens_details":{"reasoning_tokens":0},"total_tokens":13},"output":output}}));
        vec![
            initial,
            vec![
                json!({"type":"response.output_text.delta","delta":"Final café"}),
                json!({"type":"response.completed","response":{"id":"request2","status":"completed","model":"gpt-4o","service_tier":"default","usage":{"input_tokens":20,"output_tokens":5,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},"output_tokens_details":{"reasoning_tokens":0},"total_tokens":25},"output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Final café"}]}]}}),
            ],
        ]
    } else {
        let mut initial = vec![
            json!({"id":"request1","model":"fixture","choices":[{"delta":{"content":"Hidden preamble"}}]}),
        ];
        for (index, c) in calls.iter().enumerate() {
            let raw = c.arguments.to_string();
            let middle = raw.find(':').unwrap() + 1;
            initial.push(json!({"id":"request1","choices":[{"delta":{"tool_calls":[{"index":index,"id":c.id,"type":"function","function":{"name":"test_","arguments":&raw[..middle]}}]}}]}));
            initial.push(json!({"choices":[{"delta":{"tool_calls":[{"index":index,"function":{"name":"echo","arguments":&raw[middle..]}}]}}]}));
        }
        initial.push(json!({"usage":{"prompt_tokens":10,"completion_tokens":3,"cost":0.02}}));
        vec![
            initial,
            vec![
                json!({"id":"request2","model":"fixture","choices":[{"delta":{"content":"Final café"}}],"usage":{"prompt_tokens":20,"completion_tokens":5,"cost":0.03}}),
            ],
        ]
    };
    let (base, thread) = server(streams, openai);
    let provider = if openai { "openai" } else { "openrouter" };
    let mut model = db::Model {
        provider_id: provider.into(),
        id: if openai { "gpt-4o" } else { "fixture" }.into(),
        name: "fixture".into(),
        context_length: Some(100_000),
        prompt_price: None,
        completion_price: None,
        supported_parameters: vec!["tools".into()],
        reasoning: None,
        responses_compatible: None,
        fetched_at: String::new(),
        metadata: json!({}),
    };
    if openai {
        providers::openai::annotate_model(&mut model)
    } else {
        providers::openrouter::annotate_model(&mut model)
    }
    registry.preflight(Some(&model)).unwrap();
    let mut body = if openai {
        providers::openai::build_request(&f.chat, None, "", &[])
    } else {
        providers::openrouter::build_request(&f.chat, None, "", &[], Some(&model))
    };
    if openai {
        providers::openai::add_local_tools(&mut body, &registry.definitions())
    } else {
        providers::openrouter::add_local_tools(&mut body, &registry.definitions())
    }
    let mut session = providers::HttpSession {
        client: reqwest::Client::new(),
        key: "offline-key".into(),
        provider_id: provider.into(),
        body,
        context_limit: Some(100_000),
        base: Some(base),
    };
    let (_tx, rx) = watch::channel(false);
    let mut visible = String::new();
    let done = orchestration::run(
        &mut session,
        &registry,
        &f.db,
        f.context(rx),
        provider,
        Some(&model),
        &mut |d| visible.push_str(&d),
        &mut |_| {},
    )
    .await;
    assert!(
        done.completion.error.is_none(),
        "{:?}",
        done.completion.error
    );
    assert_eq!(visible, "Final café");
    assert_eq!(done.completion.prompt_tokens, Some(30));
    assert_eq!(done.completion.completion_tokens, Some(8));
    assert_eq!(done.completion.request_id.as_deref(), Some("request2"));
    assert_eq!(f.runs().len(), 2);
    assert_eq!(f.runs()[0].result, Some(json!({"echo":"café"})));
    let requests = thread.join().unwrap();
    assert_eq!(requests.len(), 2);
    if openai {
        assert_eq!(requests[1]["store"], false);
        assert!(requests[1].get("previous_response_id").is_none());
        let input = requests[1]["input"].as_array().unwrap();
        let reasoning: Vec<_> = input
            .iter()
            .filter(|item| item["type"] == "reasoning")
            .collect();
        assert_eq!(
            reasoning,
            vec![
                &json!({"type":"reasoning","id":"r","encrypted_content":"opaque","summary":[]}),
                &json!({"type":"reasoning","id":"summary","summary":[{"type":"summary_text","text":"Bounded summary"}]}),
            ]
        );
        let outputs: Vec<_> = input
            .iter()
            .filter(|i| i["type"] == "function_call_output")
            .collect();
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0]["call_id"], "call1");
        assert!(outputs[0]["output"].as_str().unwrap().contains("café"));
        assert!(done.accounting.estimated_cost_usd.unwrap() > 0.0);
        assert!(!done
            .provider_state
            .as_ref()
            .unwrap()
            .contains("function_call"));
    } else {
        let messages = requests[1]["messages"].as_array().unwrap();
        assert_eq!(messages[messages.len() - 3]["role"], "assistant");
        assert_eq!(
            messages[messages.len() - 3]["tool_calls"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(messages[messages.len() - 2]["role"], "tool");
        assert_eq!(messages[messages.len() - 2]["tool_call_id"], "call1");
        assert_eq!(messages.last().unwrap()["tool_call_id"], "call2");
        assert_eq!(done.accounting.reported_cost_usd, Some(0.05));
    }
}
#[tokio::test]
async fn openai_fragmented_sse_executes_functions_and_continues_statelessly() {
    http_loop(true).await;
}
#[tokio::test]
async fn openrouter_fragmented_sse_executes_functions_and_continues_with_tool_roles() {
    http_loop(false).await;
}

#[tokio::test]
async fn estimates_each_request_at_its_own_context_tier_and_discloses_unknown_subtotals() {
    let f = Fixture::new();
    let (_tx, rx) = watch::channel(false);
    let mut first = turn(vec![call(1, "first")], "hidden", "r1");
    first.cost = None;
    let mut second = turn(vec![], "final", "r2");
    second.cost = None;
    second.prompt_tokens = Some(20);
    second.total_tokens = Some(23);
    let model = db::Model {
        provider_id: "openrouter".into(),
        id: "fixture".into(),
        name: "Fixture".into(),
        context_length: Some(100_000),
        prompt_price: None,
        completion_price: None,
        supported_parameters: vec!["tools".into()],
        reasoning: None,
        responses_compatible: None,
        fetched_at: String::new(),
        metadata: json!({"pricing":{"prompt":"0.01","input_cache_read":"0","completion":"0.01","overrides":[{"min_prompt_tokens":15,"prompt":"0.02","input_cache_read":"0","completion":"0.02"}]}}),
    };
    let mut session = MockSession::new(vec![first, second]);
    let done = orchestration::run(
        &mut session,
        &tools::testing::registry(),
        &f.db,
        f.context(rx),
        "openrouter",
        Some(&model),
        &mut |_| {},
        &mut |_| {},
    )
    .await;
    assert!((done.accounting.estimated_cost_usd.unwrap() - 0.56).abs() < 1e-10);
    assert_eq!(
        done.accounting.pricing_snapshot.as_ref().unwrap()["incomplete"],
        false
    );
    let f = Fixture::new();
    let (_tx, rx) = watch::channel(false);
    let mut unknown = turn(vec![], "final", "r4");
    unknown.cost = None;
    unknown.prompt_tokens = None;
    let mut session = MockSession::new(vec![turn(vec![call(1, "new")], "hidden", "r3"), unknown]);
    let done = orchestration::run(
        &mut session,
        &tools::testing::registry(),
        &f.db,
        f.context(rx),
        "openrouter",
        None,
        &mut |_| {},
        &mut |_| {},
    )
    .await;
    assert_eq!(done.accounting.reported_cost_usd, Some(0.02));
    assert_eq!(
        done.accounting.pricing_snapshot.as_ref().unwrap()["incomplete"],
        true
    );
    assert_eq!(
        done.accounting.pricing_snapshot.as_ref().unwrap()["usageIncomplete"],
        true
    );
    db::finish_message(
        &f.db,
        &f.message.id,
        db::MessageOutcome {
            content: &done.completion.content,
            status: "complete",
            model: None,
            prompt_tokens: done.completion.prompt_tokens,
            completion_tokens: done.completion.completion_tokens,
            reasoning_tokens: done.completion.reasoning_tokens,
            cost_usd: done.accounting.reported_cost_usd,
            request_id: done.completion.request_id.as_deref(),
            error: None,
            provider_state: None,
            accounting: Some(&done.accounting),
            web: None,
        },
    )
    .unwrap();
    let usage = db::usage(&f.db, "conversation", Some(&f.chat.id), None, None).unwrap();
    assert_eq!(usage.unknown_cost_count, 1);
    assert_eq!(usage.reported_cost_usd, 0.02);
}
#[tokio::test]
async fn hosted_web_activity_and_costs_aggregate_without_intermediate_citation_spans() {
    let f = Fixture::new();
    let (_tx, rx) = watch::channel(false);
    let mut first = turn(vec![call(1, "first")], "hidden", "r1");
    let mut last = turn(vec![], "final", "r2");
    for t in [&mut first, &mut last] {
        t.web = crate::web::WebResult {
            enabled: true,
            used: true,
            search_calls: Some(1),
            fetch_calls: Some(0),
            activity: vec![crate::web::WebActivity {
                provider_id: "openrouter".into(),
                action: "search".into(),
                sequence: 0,
                ..Default::default()
            }],
            sources: vec![crate::web::WebSource {
                id: "s".into(),
                url: "https://example.com".into(),
                title: "Source".into(),
                position: 0,
                cited: true,
            }],
            citations: vec![crate::web::Citation {
                source_id: "s".into(),
                start_index: Some(0),
                end_index: Some(5),
                position: 0,
                index_unit: "unicode-scalar".into(),
            }],
            ..Default::default()
        };
        t.web.cost.reported_cost_usd = Some(0.005);
    }
    let mut session = MockSession::new(vec![first, last]);
    let done = orchestration::run(
        &mut session,
        &tools::testing::registry(),
        &f.db,
        f.context(rx),
        "openrouter",
        None,
        &mut |_| {},
        &mut |_| {},
    )
    .await;
    let web = done.completion.web;
    assert_eq!(web.search_calls, Some(2));
    assert_eq!(web.activity.len(), 2);
    assert_eq!(web.activity[1].sequence, 1);
    assert_eq!(web.cost.reported_cost_usd, Some(0.01));
    assert!(web.cost.included_in_reported_total);
    assert_eq!(done.accounting.reported_cost_usd, Some(0.04));
    assert_eq!(web.citations.len(), 1);
    assert_eq!(web.citations[0].source_id, "turn2-s");
    assert!(!web.sources[0].cited);
    assert!(web.sources[1].cited);
}

#[tokio::test]
async fn malformed_tool_streams_cannot_publish_intermediate_text_or_execute() {
    for openai in [true, false] {
        let f = Fixture::new();
        let events = if openai {
            vec![
                json!({"type":"response.output_text.delta","delta":"Hidden preamble"}),
                json!({"type":"response.function_call_arguments.delta","item_id":"fc","delta":"invalid missing index"}),
            ]
        } else {
            vec![
                json!({"choices":[{"delta":{"content":"Hidden preamble"}}]}),
                json!({"id":"bad-fragment-request","usage":{"prompt_tokens":10,"completion_tokens":3,"cost":0.02},"choices":[{"delta":{"tool_calls":[{"index":999999,"function":{"name":"test_echo","arguments":"{}"}}]}}]}),
            ]
        };
        let (base, thread) = server(vec![events], openai);
        let mut body = if openai {
            json!({"input":[],"stream":true,"store":false})
        } else {
            json!({"messages":[],"stream":true})
        };
        let registry = tools::testing::registry();
        if openai {
            providers::openai::add_local_tools(&mut body, &registry.definitions());
        } else {
            providers::openrouter::add_local_tools(&mut body, &registry.definitions());
        }
        let mut session = providers::HttpSession {
            client: reqwest::Client::new(),
            key: "offline".into(),
            provider_id: if openai { "openai" } else { "openrouter" }.into(),
            body,
            context_limit: Some(100_000),
            base: Some(base),
        };
        let (_tx, rx) = watch::channel(false);
        let mut visible = String::new();
        let done = orchestration::run(
            &mut session,
            &registry,
            &f.db,
            f.context(rx),
            if openai { "openai" } else { "openrouter" },
            None,
            &mut |d| visible.push_str(&d),
            &mut |_| {},
        )
        .await;
        assert!(visible.is_empty());
        assert!(done.completion.content.is_empty());
        assert!(done.completion.error.is_some());
        assert!(f.runs().is_empty());
        if !openai {
            assert_eq!(done.accounting.reported_cost_usd, Some(0.02));
            assert_eq!(done.completion.prompt_tokens, Some(10));
            assert_eq!(
                done.completion.request_id.as_deref(),
                Some("bad-fragment-request")
            );
        }
        assert_eq!(thread.join().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn production_surfaces_across_sse_iterations_are_bounded_and_keep_intermediate_text_hidden() {
    for openai in [true, false] {
        let f = Fixture::new();
        let registry = crate::surface_tools::registry(f.db.clone())
            .unwrap()
            .select(
                &crate::generation::RequestPolicy {
                    study: true,
                    visual: true,
                }
                .tools(),
            )
            .unwrap();
        let spec = |kind: &str| json!({"type":kind,"title":"Observations","description":null,"xLabel":null,"series":[{"label":"Count","valueFormat":"raw"}],"data":[{"x":1,"values":[2]}]});
        let activity = json!({"kind":"question","title":"Recall","prompt":"What changed?","answerType":"short_text","hints":[]});
        let calls = [
            ("render_chart", spec("bar")),
            ("present_learning_activity", activity),
            ("render_chart", spec("line")),
            (
                "render_explainer",
                serde_json::from_str(include_str!(
                    "../../tests/fixtures/rust-array-explainer.json"
                ))
                .unwrap(),
            ),
            ("render_chart", spec("pie")),
        ];
        let mut streams = Vec::new();
        for (index, (name, value)) in calls.iter().enumerate() {
            let raw = json!({"spec":value}).to_string();
            streams.push(if openai {vec![json!({"type":"response.output_text.delta","delta":"Hidden internal preamble"}),json!({"type":"response.completed","response":{"id":format!("r{index}"),"status":"completed","model":"gpt-4o","output":[{"type":"function_call","id":format!("fc{index}"),"call_id":format!("call{index}"),"name":name,"arguments":raw}]}})]}else{vec![json!({"id":format!("r{index}"),"model":"fixture","choices":[{"delta":{"content":"Hidden internal preamble","tool_calls":[{"index":0,"id":format!("call{index}"),"type":"function","function":{"name":name,"arguments":raw}}]}}]})]});
        }
        streams.push(if openai {vec![json!({"type":"response.output_text.delta","delta":"Visible explanation"}),json!({"type":"response.completed","response":{"id":"final","status":"completed","model":"gpt-4o","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Visible explanation"}]}]}})]}else{vec![json!({"id":"final","model":"fixture","choices":[{"delta":{"content":"Visible explanation"}}]})]});
        let (base, thread) = server(streams, openai);
        let mut body = if openai {
            json!({"model":"gpt-4o","input":[],"stream":true,"store":false})
        } else {
            json!({"model":"fixture","messages":[],"stream":true})
        };
        if openai {
            providers::openai::add_local_tools(&mut body, &registry.definitions());
        } else {
            providers::openrouter::add_local_tools(&mut body, &registry.definitions());
        }
        let mut session = providers::HttpSession {
            client: reqwest::Client::new(),
            key: "offline".into(),
            provider_id: if openai { "openai" } else { "openrouter" }.into(),
            body,
            context_limit: Some(100_000),
            base: Some(base),
        };
        let (_tx, rx) = watch::channel(false);
        let mut visible = String::new();
        let done = orchestration::run(
            &mut session,
            &registry,
            &f.db,
            f.context(rx),
            if openai { "openai" } else { "openrouter" },
            None,
            &mut |d| visible.push_str(&d),
            &mut |_| {},
        )
        .await;
        assert!(
            done.completion.error.is_none(),
            "{:?}",
            done.completion.error
        );
        assert_eq!(visible, "Visible explanation");
        let messages = db::list_messages(&f.db, &f.chat.id).unwrap();
        assert_eq!(messages[0].surfaces.len(), 4);
        assert_eq!(messages[0].tool_runs[4].status, ToolRunStatus::Failed);
        let requests = thread.join().unwrap();
        assert_eq!(requests.len(), 6);
        assert!(requests[5].to_string().contains("at most three"));
    }
}
