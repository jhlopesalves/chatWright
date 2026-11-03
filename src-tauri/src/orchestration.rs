//! One bounded logical assistant turn. The provider session owns wire state;
//! the tool registry owns dispatch. Neither historical messages nor Web are
//! routed through the local executor.
use crate::{
    cost,
    db::{self, AppResult, Db, Model},
    providers::shared::{Completion, ProviderTurn},
    tools::{self, ToolContext, ToolRegistry, ToolResult, ToolRunStatus},
};
use std::{collections::HashMap, future::Future, pin::Pin};
use tokio::sync::watch;

pub type TurnFuture<'a> =
    Pin<Box<dyn Future<Output = AppResult<(ProviderTurn, Option<String>)>> + Send + 'a>>;
pub trait ProviderSession: Send {
    fn turn<'a>(
        &'a mut self,
        cancel: watch::Receiver<bool>,
        on_delta: &'a mut (dyn FnMut(String) + Send),
        on_web: &'a mut (dyn FnMut(String) + Send),
    ) -> TurnFuture<'a>;
    fn continue_with_tools(&mut self, turn: &ProviderTurn, results: &[ToolResult])
        -> AppResult<()>;
    fn preflight(&self) -> AppResult<()>;
    fn interrupted(&self, error: String) -> Completion {
        Completion {
            error: Some(error),
            ..Default::default()
        }
    }
}
pub struct LogicalCompletion {
    pub completion: Completion,
    pub provider_state: Option<String>,
    pub accounting: cost::Accounting,
}

fn add_tokens(target: &mut Option<i64>, value: Option<i64>) {
    // Retain observed consumption as a lower bound when a later request fails.
    *target = match (*target, value) {
        (Some(a), Some(b)) => a.checked_add(b),
        (a, b) => a.or(b),
    };
}
fn add_money(target: &mut Option<f64>, value: Option<f64>) {
    if let Some(value) = value {
        *target = Some(target.unwrap_or(0.0) + value);
    }
}
struct Totals {
    completion: Completion,
    reported: Option<f64>,
    estimated: Option<f64>,
    incomplete: bool,
    usage_incomplete: bool,
    snapshots: Vec<serde_json::Value>,
    turns: usize,
    known_service_tier: Option<String>,
    unknown_service_tier: bool,
}
impl Totals {
    fn new() -> Self {
        Self {
            completion: Completion::default(),
            reported: None,
            estimated: None,
            incomplete: false,
            usage_incomplete: false,
            snapshots: Vec::new(),
            turns: 0,
            known_service_tier: None,
            unknown_service_tier: false,
        }
    }
    fn add(&mut self, provider: &str, model: Option<&Model>, done: &mut Completion) {
        self.turns += 1;
        self.usage_incomplete |= [
            done.prompt_tokens,
            done.completion_tokens,
            done.reasoning_tokens,
            done.cached_input_tokens,
            done.cache_write_input_tokens,
            done.total_tokens,
        ]
        .iter()
        .any(Option::is_none);
        let mut actual = model.cloned();
        if let Some(id) = done.model.as_deref() {
            if provider == "openai" {
                if let Some(model) = &mut actual {
                    model.id = id.into();
                    crate::providers::openai::annotate_model(model);
                }
            } else if actual.as_ref().is_some_and(|model| model.id != id) {
                actual = None;
            }
        }
        done.web.cost = cost::web_account(provider, actual.as_ref(), done);
        let account = cost::account(provider, actual.as_ref(), done);
        self.incomplete |= account.cost_source.is_none()
            || ((done.web.enabled || done.web.used)
                && done.web.cost.unknown
                && !done.web.cost.included_in_reported_total);
        add_money(&mut self.reported, account.reported_cost_usd);
        add_money(&mut self.estimated, account.estimated_cost_usd);
        self.snapshots.push(serde_json::json!({"requestId":done.request_id,"modelId":done.model,"reportedCostUsd":account.reported_cost_usd,"estimatedCostUsd":account.estimated_cost_usd,"pricing":account.pricing_snapshot,"usage":{"input":done.prompt_tokens,"output":done.completion_tokens,"reasoning":done.reasoning_tokens,"cachedInput":done.cached_input_tokens,"cacheWriteInput":done.cache_write_input_tokens,"total":done.total_tokens}}));
        let total = &mut self.completion;
        add_tokens(&mut total.prompt_tokens, done.prompt_tokens);
        add_tokens(&mut total.completion_tokens, done.completion_tokens);
        add_tokens(&mut total.reasoning_tokens, done.reasoning_tokens);
        add_tokens(&mut total.cached_input_tokens, done.cached_input_tokens);
        add_tokens(
            &mut total.cache_write_input_tokens,
            done.cache_write_input_tokens,
        );
        add_tokens(&mut total.total_tokens, done.total_tokens);
        total.request_id = done.request_id.clone();
        total.model = done.model.clone();
        match &done.service_tier {
            None => self.unknown_service_tier = true,
            Some(tier) => match &self.known_service_tier {
                None => self.known_service_tier = Some(tier.clone()),
                Some(known) if known != tier => self.known_service_tier = Some("mixed".into()),
                _ => {}
            },
        }
        // Missing metadata cannot establish a tier for the whole logical turn.
        // Keep known disagreement even when another request omitted its tier.
        total.service_tier =
            if self.known_service_tier.as_deref() == Some("mixed") || !self.unknown_service_tier {
                self.known_service_tier.clone()
            } else {
                None
            };
        let web = &mut total.web;
        let had_web = web.enabled || web.used;
        web.enabled |= done.web.enabled;
        web.used |= done.web.used;
        if self.turns == 1 {
            web.search_calls = done.web.search_calls;
            web.fetch_calls = done.web.fetch_calls;
        } else {
            web.search_calls = match (web.search_calls, done.web.search_calls) {
                (Some(a), Some(b)) => a.checked_add(b),
                _ => None,
            };
            web.fetch_calls = match (web.fetch_calls, done.web.fetch_calls) {
                (Some(a), Some(b)) => a.checked_add(b),
                _ => None,
            };
        }
        for activity in &done.web.activity {
            let mut activity = activity.clone();
            activity.sequence = web.activity.len() as i64;
            web.activity.push(activity);
        }
        // Only final-turn citations have offsets into the visible answer. Keep
        // intermediate sources as uncited diagnostic provenance with unique IDs.
        let prefix = if self.turns == 1 {
            String::new()
        } else {
            format!("turn{}-", self.turns)
        };
        for source in &done.web.sources {
            let mut source = source.clone();
            source.id = format!("{prefix}{}", source.id);
            source.position = web.sources.len() as i64;
            source.cited = false;
            web.sources.push(source);
        }
        web.cost.unknown |= done.web.cost.unknown;
        add_money(
            &mut web.cost.reported_cost_usd,
            done.web.cost.reported_cost_usd,
        );
        add_money(
            &mut web.cost.estimated_cost_usd,
            done.web.cost.estimated_cost_usd,
        );
        web.cost.included_in_reported_total = if !had_web {
            done.web.cost.included_in_reported_total
        } else {
            web.cost.included_in_reported_total && done.web.cost.included_in_reported_total
        };
        web.cost.cost_source = match (web.cost.reported_cost_usd, web.cost.estimated_cost_usd) {
            (Some(_), Some(_)) => Some("mixed-accounted".into()),
            (Some(_), _) => Some("provider-reported".into()),
            (_, Some(_)) => Some("local-estimate".into()),
            _ => None,
        };
        web.cost.pricing_snapshot = done.web.cost.pricing_snapshot.clone();
        web.warning = done.web.warning.clone().or(web.warning.take());
    }
    fn finish(
        mut self,
        done: Option<Completion>,
        state: Option<String>,
        error: Option<String>,
    ) -> LogicalCompletion {
        if let Some(done) = done {
            self.completion.content = done.content;
            self.completion.error = done.error;
            let prefix = if self.turns == 1 {
                String::new()
            } else {
                format!("turn{}-", self.turns)
            };
            self.completion.web.citations = done
                .web
                .citations
                .into_iter()
                .map(|mut c| {
                    c.source_id = format!("{prefix}{}", c.source_id);
                    c
                })
                .collect();
            for source in &mut self.completion.web.sources {
                source.cited = self
                    .completion
                    .web
                    .citations
                    .iter()
                    .any(|c| c.source_id == source.id);
            }
        }
        if error.is_some() {
            self.completion.error = error;
        }
        let accounting = cost::Accounting {
            cached_input_tokens: self.completion.cached_input_tokens,
            cache_write_input_tokens: self.completion.cache_write_input_tokens,
            total_tokens: self.completion.total_tokens,
            service_tier: self.completion.service_tier.clone(),
            reported_cost_usd: self.reported,
            estimated_cost_usd: self.estimated,
            cost_source: match (self.reported, self.estimated) {
                (Some(_), Some(_)) => Some("mixed-accounted".into()),
                (Some(_), _) => Some("provider-reported".into()),
                (_, Some(_)) => Some("local-estimate".into()),
                _ => None,
            },
            pricing_snapshot: if self.turns <= 1 {
                self.snapshots
                    .first()
                    .and_then(|s| s.get("pricing"))
                    .filter(|s| !s.is_null())
                    .cloned()
            } else {
                Some(
                    serde_json::json!({"turns":self.snapshots,"incomplete":self.incomplete,"usageIncomplete":self.usage_incomplete}),
                )
            },
        };
        LogicalCompletion {
            completion: self.completion,
            provider_state: state,
            accounting,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run(
    session: &mut dyn ProviderSession,
    registry: &ToolRegistry,
    db: &Db,
    context: ToolContext,
    provider: &str,
    model: Option<&Model>,
    on_delta: &mut (dyn FnMut(String) + Send),
    on_web: &mut (dyn FnMut(String) + Send),
) -> LogicalCompletion {
    let mut totals = Totals::new();
    let mut repeats = HashMap::new();
    let mut count = 0usize;
    let buffering = !registry.is_empty();
    for iteration in 0..=tools::MAX_TOOL_ITERATIONS {
        if let Err(error) = context.check_cancelled().and_then(|_| session.preflight()) {
            return totals.finish(None, None, Some(error));
        }
        let mut ignored = |_: String| {};
        let result = session
            .turn(
                context.cancel.clone(),
                if buffering {
                    &mut ignored
                } else {
                    &mut *on_delta
                },
                on_web,
            )
            .await;
        let (mut turn, state) = match result {
            Ok(value) => value,
            Err(error) => {
                let mut done = session.interrupted(error);
                totals.add(provider, model, &mut done);
                return totals.finish(Some(done), None, None);
            }
        };
        totals.add(provider, model, &mut turn.completion);
        if !turn.requests_local_tools {
            if let Err(error) = context.check_cancelled() {
                turn.completion.error = Some(error);
            }
            if buffering {
                on_delta(turn.content.clone());
            }
            let state = if turn.error.is_none() { state } else { None };
            return totals.finish(Some(turn.completion), state, None);
        }
        if let Some(error) = turn.error.clone() {
            return totals.finish(None, None, Some(error));
        }
        if registry.is_empty() {
            return totals.finish(
                None,
                None,
                Some("Provider returned unrequested local tool calls".into()),
            );
        }
        if iteration == tools::MAX_TOOL_ITERATIONS
            || turn.tool_calls.len() > tools::MAX_TOOL_CALLS_PER_TURN
            || count + turn.tool_calls.len() > tools::MAX_TOOL_CALLS_TOTAL
        {
            return totals.finish(
                None,
                None,
                Some("Local tool-loop iteration/call limit reached".into()),
            );
        }
        let mut results = Vec::new();
        for call in &turn.tool_calls {
            if let Err(error) = context.check_cancelled() {
                return totals.finish(None, None, Some(error));
            }
            let key = format!("{}:{}", call.name, tools::canonical_json(&call.arguments));
            let repeated = repeats.entry(key).or_insert(0);
            *repeated += 1;
            if *repeated > 2 {
                return totals.finish(
                    None,
                    None,
                    Some("Local tool-loop repeated an identical call more than twice".into()),
                );
            }
            let id = match db::request_tool_run(
                db,
                &context.message_id,
                call,
                count,
                turn.request_id.as_deref(),
            ) {
                Ok(id) => id,
                Err(error) => return totals.finish(None, None, Some(error)),
            };
            count += 1;
            if let Err(error) = db::update_tool_run(db, &id, ToolRunStatus::Running, None, None) {
                return totals.finish(None, None, Some(error));
            }
            let execution_context = ToolContext {
                run_id: Some(id.clone()),
                ..context.clone()
            };
            let result = registry.execute(call, &execution_context).await;
            match result {
                Ok(result) => {
                    let status = if result.is_error {
                        ToolRunStatus::Failed
                    } else {
                        ToolRunStatus::Complete
                    };
                    let error = result
                        .output
                        .get("error")
                        .and_then(serde_json::Value::as_str);
                    if let Err(error) = db::update_tool_run(db, &id, status, Some(&result), error) {
                        return totals.finish(None, None, Some(error));
                    }
                    results.push(result);
                }
                Err(error) => {
                    let persist =
                        db::update_tool_run(db, &id, ToolRunStatus::Cancelled, None, Some(&error));
                    return totals.finish(None, None, Some(persist.err().unwrap_or(error)));
                }
            }
            if let Err(error) = context.check_cancelled() {
                return totals.finish(None, None, Some(error));
            }
        }
        if let Err(error) = context
            .check_cancelled()
            .and_then(|_| session.continue_with_tools(&turn, &results))
        {
            return totals.finish(None, None, Some(error));
        }
    }
    unreachable!("bounded loop always returns")
}

#[cfg(test)]
#[path = "orchestration/tool_accounting_tests.rs"]
mod tool_accounting_tests;
