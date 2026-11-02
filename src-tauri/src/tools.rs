//! Application-owned local functions. Providers only describe calls; dispatch is
//! restricted to the request's selected registry.
use crate::db::{AppResult, Model};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};
use tokio::sync::watch;

pub const MAX_TOOL_ITERATIONS: usize = 6;
pub const MAX_TOOL_CALLS_TOTAL: usize = 8;
pub const MAX_TOOL_CALLS_PER_TURN: usize = 4;
pub const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
    #[serde(skip)]
    pub argument_error: Option<String>,
}
impl ToolCall {
    pub fn parse(id: String, name: String, raw: &str) -> AppResult<Self> {
        if id.is_empty()
            || id.len() > 128
            || !id.bytes().all(|b| b.is_ascii_graphic())
            || !valid_name(&name)
        {
            return Err("Provider returned an invalid tool call identity/name".into());
        }
        if raw.len() > MAX_ARGUMENT_BYTES {
            return Err("Tool arguments exceed the 64 KiB limit".into());
        }
        let (arguments, argument_error) = match serde_json::from_str::<Value>(raw) {
            Ok(value) if value.is_object() => (value, None),
            _ => (
                Value::Null,
                Some("Tool arguments must be a valid JSON object".into()),
            ),
        };
        Ok(Self {
            id,
            name,
            arguments,
            argument_error,
        })
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    pub call_id: String,
    pub tool_name: String,
    pub output: Value,
    pub is_error: bool,
}
impl ToolResult {
    pub fn error(call: &ToolCall, message: &str) -> Self {
        Self {
            call_id: call.id.clone(),
            tool_name: call.name.clone(),
            output: json!({"error":message}),
            is_error: true,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolRunStatus {
    Requested,
    Running,
    Complete,
    Failed,
    Cancelled,
}
impl ToolRunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Running => "running",
            Self::Complete => "complete",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRun {
    pub id: String,
    pub call_id: String,
    pub tool_name: String,
    pub arguments: Value,
    pub result: Option<Value>,
    pub status: ToolRunStatus,
    pub sequence: usize,
    pub provider_request_id: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
}

/// IDs are explicit authority, not ambient filesystem access. A later broker
/// can use these identities to bridge application events without changing loops.
#[derive(Clone)]
pub struct ToolContext {
    pub conversation_id: String,
    pub message_id: String,
    /// Supplied by orchestration only after the provenance row exists.
    pub run_id: Option<String>,
    pub permitted_attachment_ids: Vec<String>,
    pub cancel: watch::Receiver<bool>,
}
impl ToolContext {
    pub fn check_cancelled(&self) -> AppResult<()> {
        if self.conversation_id.is_empty()
            || self.message_id.is_empty()
            || self.permitted_attachment_ids.iter().any(String::is_empty)
        {
            return Err("Invalid tool execution context".into());
        }
        if *self.cancel.borrow() {
            Err("Generation stopped".into())
        } else {
            Ok(())
        }
    }
}
pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = AppResult<Value>> + Send + 'a>>;
/// Executors must honour the watch signal and cancel owned external work when
/// their future is dropped. A later event broker can live inside the executor;
/// the orchestrator depends only on this future and its structured JSON result.
pub trait ToolExecutor: Send + Sync {
    fn execute<'a>(&'a self, arguments: &'a Value, context: &'a ToolContext) -> ToolFuture<'a>;
}
#[derive(Clone)]
struct RegisteredTool {
    definition: ToolDefinition,
    executor: Arc<dyn ToolExecutor>,
}
#[derive(Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, RegisteredTool>,
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn validate_schema(value: &Value, depth: usize) -> AppResult<()> {
    if depth > 32 {
        return Err("Tool schema nesting exceeds limit".into());
    }
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                if matches!(
                    key.as_str(),
                    "$ref" | "$dynamicRef" | "$recursiveRef" | "$id" | "$schema"
                ) {
                    return Err("Tool schemas must be self-contained without references".into());
                }
                validate_schema(value, depth + 1)?;
            }
        }
        Value::Array(values) => {
            for value in values {
                validate_schema(value, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}
impl ToolRegistry {
    pub fn select(&self, names: &[&str]) -> AppResult<Self> {
        let mut tools = BTreeMap::new();
        for name in names {
            let tool = self
                .tools
                .get(*name)
                .ok_or("A requested mode is unavailable.")?;
            tools.insert((*name).into(), tool.clone());
        }
        Ok(Self { tools })
    }
    pub fn new(entries: Vec<(ToolDefinition, Arc<dyn ToolExecutor>)>) -> AppResult<Self> {
        let mut tools = BTreeMap::new();
        if entries.len() > 32 {
            return Err("Too many local tool definitions".into());
        }
        for (definition, executor) in entries {
            if !valid_name(&definition.name)
                || definition.description.len() > 4096
                || definition.input_schema.to_string().len() > 32 * 1024
                || definition.input_schema["type"] != "object"
            {
                return Err("Invalid local tool definition".into());
            }
            validate_schema(&definition.input_schema, 0)?;
            check_input_schema(&definition.input_schema, 0)?;
            if tools
                .insert(
                    definition.name.clone(),
                    RegisteredTool {
                        definition,
                        executor,
                    },
                )
                .is_some()
            {
                return Err("Duplicate tool name".into());
            }
        }
        Ok(Self { tools })
    }
    pub fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.values().map(|t| t.definition.clone()).collect()
    }
    pub fn get(&self, name: &str) -> Option<&ToolDefinition> {
        self.tools.get(name).map(|t| &t.definition)
    }
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
    pub fn preflight(&self, model: Option<&Model>) -> AppResult<()> {
        if !self.is_empty()
            && !model.is_some_and(|m| m.metadata["tools"]["supportsFunctions"] == true)
        {
            return Err("Local function tools are unsupported or unverified for this model. Choose a model with verified function-tool support.".into());
        }
        Ok(())
    }
    pub async fn execute(&self, call: &ToolCall, context: &ToolContext) -> AppResult<ToolResult> {
        context.check_cancelled()?;
        if let Some(error) = &call.argument_error {
            return Ok(ToolResult::error(call, error));
        }
        if !valid_name(&call.name)
            || !call.arguments.is_object()
            || call.arguments.to_string().len() > MAX_ARGUMENT_BYTES
        {
            return Ok(ToolResult::error(
                call,
                "Invalid or oversized tool arguments",
            ));
        }
        if self.get(&call.name).is_none() {
            return Ok(ToolResult::error(call, "Unknown tool"));
        }
        let Some(tool) = self.tools.get(&call.name) else {
            return Ok(ToolResult::error(call, "Unknown tool"));
        };
        if !arguments_match(&tool.definition.input_schema, &call.arguments) {
            return Ok(ToolResult::error(
                call,
                "Arguments do not match the registered tool schema",
            ));
        }
        let mut cancel = context.cancel.clone();
        let output = tokio::select! {
            biased;
            _=cancel.changed()=>{return Err("Generation stopped".into());}
            output=tool.executor.execute(&call.arguments,context)=>output,
        };
        context.check_cancelled()?;
        Ok(match output {
            Ok(output) if output.to_string().len() <= MAX_OUTPUT_BYTES => ToolResult {
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                output,
                is_error: false,
            },
            Ok(_) => ToolResult::error(
                call,
                "Tool output exceeds the 256 KiB limit; no partial output was returned",
            ),
            Err(error) => ToolResult::error(call, &error.chars().take(1024).collect::<String>()),
        })
    }
}

/// Shared bounded reconstruction; adapters own the wire-specific identity/index.
#[derive(Default)]
pub(crate) struct PendingCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}
impl PendingCall {
    pub fn append(
        &mut self,
        id: Option<&str>,
        name: Option<&str>,
        arguments: Option<&str>,
    ) -> AppResult<()> {
        if let Some(id) = id {
            if !self.id.is_empty() && self.id != id {
                return Err("Tool call identity changed during streaming".into());
            }
            self.id = id.into();
        }
        if let Some(name) = name {
            self.name.push_str(name);
        }
        if let Some(arguments) = arguments {
            self.arguments.push_str(arguments);
        }
        if self.id.len() > 128 || self.name.len() > 64 || self.arguments.len() > MAX_ARGUMENT_BYTES
        {
            return Err("Provider tool call exceeds bounded name/argument limits".into());
        }
        Ok(())
    }
    pub fn finish(self) -> AppResult<ToolCall> {
        ToolCall::parse(self.id, self.name, &self.arguments)
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    pub struct Echo;
    impl ToolExecutor for Echo {
        fn execute<'a>(&'a self, args: &'a Value, context: &'a ToolContext) -> ToolFuture<'a> {
            Box::pin(async move {
                context.check_cancelled()?;
                let text = args
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or("Expected text string")?;
                if args.as_object().is_none_or(|a| a.len() != 1) {
                    return Err("Unexpected argument".into());
                }
                Ok(json!({"echo":text}))
            })
        }
    }
    pub fn definition() -> ToolDefinition {
        ToolDefinition {
            name: "test_echo".into(),
            description: "Return exact input for offline tests".into(),
            input_schema: json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false}),
        }
    }
    pub fn registry() -> ToolRegistry {
        ToolRegistry::new(vec![(definition(), Arc::new(Echo))]).unwrap()
    }
}

/// Sort object keys recursively even if serde_json's preserve_order feature is
/// enabled later. This defines provenance storage and repeated-call identity.
pub fn canonical_json(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let keys: std::collections::BTreeMap<_, _> =
                    map.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
                json!(keys)
            }
            Value::Array(values) => Value::Array(values.iter().map(sorted).collect()),
            _ => value.clone(),
        }
    }
    sorted(value).to_string()
}

/// A deliberately small strict-schema subset shared by both adapters. Reject
/// unsupported vocabulary at registration instead of pretending to validate it.
fn check_input_schema(schema: &Value, depth: usize) -> AppResult<()> {
    if depth > 24 {
        return Err("Tool schema nesting exceeds limit".into());
    }
    let map = schema.as_object().ok_or("Tool schemas must be objects")?;
    for key in map.keys() {
        if ![
            "type",
            "properties",
            "required",
            "additionalProperties",
            "items",
            "enum",
            "description",
            "title",
            "anyOf",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unsupported local tool schema keyword: {key}"));
        }
    }
    if let Some(branches) = map.get("anyOf") {
        let branches = branches
            .as_array()
            .filter(|items| !items.is_empty() && items.len() <= 8)
            .ok_or("Invalid tool schema alternatives")?;
        if map.len() != 1 {
            return Err("Schema alternatives cannot have sibling constraints".into());
        }
        for branch in branches {
            check_input_schema(branch, depth + 1)?;
        }
        return Ok(());
    }
    let types: Vec<&str> = if let Some(types) = schema["type"].as_array() {
        types
            .iter()
            .map(|v| v.as_str().ok_or_else(|| "Invalid schema type".to_owned()))
            .collect::<AppResult<_>>()?
    } else {
        vec![schema["type"].as_str().ok_or("Missing schema type")?]
    };
    if types.is_empty()
        || types.iter().any(|t| {
            ![
                "object", "array", "string", "integer", "number", "boolean", "null",
            ]
            .contains(t)
        })
    {
        return Err("Invalid tool schema type".into());
    }
    if let Some(values) = schema.get("enum") {
        if !values.is_array() || values.as_array().is_some_and(|a| a.is_empty()) {
            return Err("Invalid tool schema enum".into());
        }
    }
    if types.contains(&"object") {
        let properties = schema["properties"]
            .as_object()
            .ok_or("Object tool schema needs properties")?;
        let required = schema["required"]
            .as_array()
            .ok_or("Object tool schema needs required fields")?;
        if schema["additionalProperties"] != false
            || required.len() != properties.len()
            || !properties.keys().all(|k| required.iter().any(|v| v == k))
        {
            return Err("Tool object schemas must require all properties and forbid additional properties (use nullable types for optional values)".into());
        }
        for property in properties.values() {
            check_input_schema(property, depth + 1)?;
        }
    }
    if types.contains(&"array") {
        check_input_schema(&schema["items"], depth + 1)?;
    }
    Ok(())
}
fn arguments_match(schema: &Value, value: &Value) -> bool {
    if let Some(branches) = schema["anyOf"].as_array() {
        return branches.iter().any(|branch| arguments_match(branch, value));
    }
    let matches = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    };
    if !(schema["type"].as_str().is_some_and(matches)
        || schema["type"]
            .as_array()
            .is_some_and(|a| a.iter().any(|t| t.as_str().is_some_and(matches))))
    {
        return false;
    }
    if schema
        .get("enum")
        .is_some_and(|e| !e.as_array().is_some_and(|a| a.contains(value)))
    {
        return false;
    }
    if let Some(object) = value.as_object() {
        let Some(properties) = schema["properties"].as_object() else {
            return false;
        };
        if object.len() != properties.len()
            || !properties
                .iter()
                .all(|(key, s)| object.get(key).is_some_and(|v| arguments_match(s, v)))
        {
            return false;
        }
    }
    if let Some(array) = value.as_array() {
        if !array.iter().all(|v| arguments_match(&schema["items"], v)) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    fn context() -> (watch::Sender<bool>, ToolContext) {
        let (tx, cancel) = watch::channel(false);
        (
            tx,
            ToolContext {
                conversation_id: "conversation".into(),
                message_id: "message".into(),
                run_id: None,
                permitted_attachment_ids: vec![],
                cancel,
            },
        )
    }
    #[test]
    fn definitions_validate_names_schemas_references_and_duplicates() {
        let registry = testing::registry();
        assert!(registry.get("test_echo").is_some());
        assert_eq!(registry.definitions().len(), 1);
        assert!(ToolRegistry::new(vec![]).unwrap().is_empty());
        for name in ["", "bad name", "../shell", "bad:name", &"x".repeat(65)] {
            let mut def = testing::definition();
            def.name = name.into();
            assert!(ToolRegistry::new(vec![(def, Arc::new(testing::Echo))]).is_err());
        }
        for schema in [
            json!([]),
            json!({"type":"array"}),
            json!({"type":"object","$ref":"https://never-fetch.invalid"}),
            json!({"type":"object","properties":{"x":{"$ref":"#/$defs/x"}},"required":["x"],"additionalProperties":false}),
            json!({"type":"object","properties":{},"required":[],"additionalProperties":true}),
        ] {
            let mut def = testing::definition();
            def.input_schema = schema;
            assert!(ToolRegistry::new(vec![(def, Arc::new(testing::Echo))]).is_err());
        }
        let mut def = testing::definition();
        def.description = "x".repeat(4097);
        assert!(ToolRegistry::new(vec![(def, Arc::new(testing::Echo))]).is_err());
        assert!(ToolRegistry::new(vec![
            (testing::definition(), Arc::new(testing::Echo)),
            (testing::definition(), Arc::new(testing::Echo))
        ])
        .is_err());
    }
    #[tokio::test]
    async fn dispatch_validates_json_schema_unknown_names_and_byte_limits() {
        let registry = testing::registry();
        let (_tx, ctx) = context();
        let call =
            ToolCall::parse("call".into(), "test_echo".into(), r#"{"text":"café"}"#).unwrap();
        assert_eq!(
            registry.execute(&call, &ctx).await.unwrap().output,
            json!({"echo":"café"})
        );
        for raw in [
            "{bad",
            "[]",
            r#"{"text":5}"#,
            r#"{"text":"x","extra":true}"#,
        ] {
            let call = ToolCall::parse("call".into(), "test_echo".into(), raw).unwrap();
            assert!(registry.execute(&call, &ctx).await.unwrap().is_error);
        }
        let unknown = ToolCall::parse("call".into(), "unknown".into(), "{}").unwrap();
        assert!(registry.execute(&unknown, &ctx).await.unwrap().is_error);
        assert!(ToolCall::parse(
            "call".into(),
            "test_echo".into(),
            &"x".repeat(MAX_ARGUMENT_BYTES + 1)
        )
        .is_err());
        struct Large;
        impl ToolExecutor for Large {
            fn execute<'a>(&'a self, _: &'a Value, _: &'a ToolContext) -> ToolFuture<'a> {
                Box::pin(async { Ok(json!({"large":"x".repeat(MAX_OUTPUT_BYTES)})) })
            }
        }
        let registry = ToolRegistry::new(vec![(testing::definition(), Arc::new(Large))]).unwrap();
        assert!(registry.execute(&call, &ctx).await.unwrap().output["error"]
            .as_str()
            .unwrap()
            .contains("256 KiB"));
    }
    #[tokio::test]
    async fn cancellation_interrupts_an_async_executor_and_prevents_dispatch() {
        struct Pending;
        impl ToolExecutor for Pending {
            fn execute<'a>(&'a self, _: &'a Value, _: &'a ToolContext) -> ToolFuture<'a> {
                Box::pin(std::future::pending())
            }
        }
        let registry = ToolRegistry::new(vec![(testing::definition(), Arc::new(Pending))]).unwrap();
        let (tx, ctx) = context();
        let call = ToolCall::parse("c".into(), "test_echo".into(), r#"{"text":"x"}"#).unwrap();
        let execution = registry.execute(&call, &ctx);
        let stop = async {
            tokio::task::yield_now().await;
            tx.send(true).unwrap();
        };
        let (result, _) = tokio::join!(execution, stop);
        assert!(result.unwrap_err().contains("stopped"));
        assert!(registry.execute(&call, &ctx).await.is_err());
    }
    #[test]
    fn canonical_repetition_identity_ignores_object_key_order() {
        assert_eq!(
            canonical_json(&json!({"b":{"z":1,"a":2},"a":0})),
            r#"{"a":0,"b":{"a":2,"z":1}}"#
        );
    }
}
