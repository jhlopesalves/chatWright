//! Generation reservations, cancellation and deletion coordination.

use crate::{db::AppResult, state::AppState};
use std::collections::HashMap;
use tokio::sync::watch;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum RequestMode {
    Study,
    Visual,
}
impl RequestMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Study => "study",
            Self::Visual => "visual",
        }
    }
}

/// Personal Chat-specific constraints and quality expectations for bespoke
/// Artifacts. Kept operational and short: the model already knows web
/// development; it needs the sandbox, fence and interaction contract. The fence
/// rule mirrors `artifactCandidates()`, which deliberately associates separate
/// CSS/JS fences only when a response contains exactly one HTML document.
const ARTIFACT_VISUAL_GUIDANCE: &str = "\
Artifact authoring (only when an Artifact is genuinely warranted; native tools remain the default):
- Offline and self-contained: Artifacts run in an isolated sandbox with no network. Use only browser-native HTML, CSS and JavaScript (DOM, SVG, Canvas) and inline any data. Never rely on CDN scripts, npm or remote module imports, remote fonts, images or stylesheets, fetch/XHR/WebSocket or any other network resource.
- Fences: for one Artifact, emit exactly one html fence plus optional css and js fences; Personal Chat combines them. If a response deliberately contains several HTML Artifacts, put each document's CSS and JavaScript inline inside its own html fence; never emit separate css/js fences shared by several documents.
- When the user asks for something interactive, animated, dynamic, manipulable or moving, implement perceptible motion or direct manipulation; a clickable sequence of static frames is insufficient.
- Continuity: build persistent DOM/SVG objects once, keep references and update their transform, opacity, fill/stroke or attributes; do not rebuild innerHTML or the whole SVG per step. Preserve object identity between states so changes move, fade or re-emphasise instead of hard-cutting.
- Causality: when one change causes another, stage them in order (the cause, a brief readable intermediate state, then the effect) instead of changing every property at once.
- Pacing guide: UI feedback ~120-200ms; semantic emphasis ~200-350ms; object movement ~350-650ms; autoplay dwells after each motion long enough to inspect the result. No bouncing, elastic overshoot, gratuitous pulsing, multi-second theatrics or constant idle motion. Prefer CSS transitions for state interpolation and requestAnimationFrame for continuous motion or simulation.
- State and controls: derive rendering from one explicit state model (e.g. currentStep); Reset restores a deterministic initial state. Multi-step or autoplaying explanations get real Previous, Play/Pause, Next and Reset controls where meaningful; omit them for single-state or free-form demos. Prefer direct manipulation (drag, slider, select, toggle, hover/focus inspection) where it reveals relationships, and give every interaction immediate visible feedback.
- Timers: never run overlapping playback timers; Pause, Reset, reaching the final step and document hiding (visibilitychange) stop playback; cancel unneeded animation frames.
- Responsive: fit the iframe viewport rather than a fixed desktop size and use the available area; size SVG/Canvas to the container, recompute layout on resize (ResizeObserver), scale Canvas for devicePixelRatio, keep controls reachable at narrow widths and avoid page-level overflow.
- Reduced motion: honour matchMedia('(prefers-reduced-motion: reduce)') by making transitions immediate or minimal while keeping every state change, control and meaning.
- Accessibility: use native buttons and inputs; custom interactive objects need accessible labels, keyboard operation and visible focus; never make essential interaction mouse-only. Do not convey state by colour alone (add position, shape, border, label or text) and keep the palette restrained and coherent.";

/// A policy belongs to one logical user turn, including retries of that turn.
#[derive(Clone, Copy, Default)]
pub struct RequestPolicy {
    pub study: bool,
    pub visual: bool,
}
impl RequestPolicy {
    pub fn from_modes(modes: &[RequestMode]) -> Self {
        Self {
            study: modes.contains(&RequestMode::Study),
            visual: modes.contains(&RequestMode::Visual),
        }
    }
    pub fn tools(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.study {
            names.push("present_learning_activity");
        }
        if self.visual {
            names.extend(["render_chart", "render_diagram", "render_explainer"]);
        }
        names
    }
    pub fn instructions(self) -> String {
        let mut parts = Vec::new();
        if self.study {
            parts.push("Study mode: Build understanding incrementally. Use active recall and application when useful, explain when needed, and give feedback on the learner's attempts. Ask questions that test understanding without forcing a quiz into every response. Avoid revealing a full solution while the learner is attempting a task. Adapt difficulty to demonstrated understanding. Use present_learning_activity for useful structured questions, exercises or checkpoints; never include hidden solutions or grading keys.");
        }
        if self.visual {
            parts.push("Visual mode: An explicit request for a visual or interactive explanation is a strong output requirement. Choose spatial structure, semantic emphasis and user-controlled steps: render_chart for quantitative relationships; render_diagram for genuine graphs, hierarchies and timelines; render_explainer for indexed sequences, slices/ranges, iteration, changing algorithm state, before/after comparisons and memory/binding/ownership models. For indexing, slicing and iteration over an array, use a sequence explainer with aligned indices, ranges and moving pointers. Do not replace a naturally spatial explanation with a vertical list of text cards or generic graph nodes. Add concise interpretation without repeating every visual detail in prose. Prefer native visual tools when their bounded grammar expresses the concept well; use the existing sandboxed HTML/CSS/JavaScript Artifact route for bespoke interaction that genuinely exceeds it, such as draggable regression points or a custom simulation. Native surfaces never accept raw HTML/SVG, CSS, JavaScript, URLs or model-controlled coordinates. At most three visual surfaces (charts, diagrams and explainers combined) per response.");
            parts.push(ARTIFACT_VISUAL_GUIDANCE);
        }
        if self.study && self.visual {
            parts.push("Use visuals as teaching objects, not decoration. Where useful, let the learner inspect or step through the representation before reasoning about it. A follow-up learning activity is optional; do not force a quiz or visual into every explanation.");
        }
        parts.join("\n\n")
    }
    pub fn apply(self, provider: &str, body: &mut serde_json::Value) {
        let instructions = self.instructions();
        if instructions.is_empty() {
            return;
        }
        if provider == "openai" {
            let previous = body["instructions"].as_str().unwrap_or_default();
            body["instructions"] =
                serde_json::json!(format!("{previous}\n\n{instructions}").trim());
        } else if let Some(messages) = body["messages"].as_array_mut() {
            messages.insert(
                0,
                serde_json::json!({"role":"system", "content":instructions}),
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Preparing,
    Active,
}

struct Entry {
    cancel: watch::Sender<bool>,
    done: watch::Receiver<bool>,
    assistant_id: Option<String>,
    phase: Phase,
    operation_id: Option<String>,
}

const MAX_UNCLAIMED_OPERATIONS: usize = 128;
const OPERATION_LIFETIME: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Default)]
pub(crate) struct Generations {
    active: HashMap<String, Entry>,
    // Presence grants permission to reserve once. Stop removes permission;
    // missing or expired identities fail closed, so no tombstone is needed.
    unclaimed: HashMap<String, std::time::Instant>,
    pub(crate) deleting: HashMap<String, usize>,
    deleting_assistants: HashMap<String, usize>,
}

type Coordination = std::sync::Arc<std::sync::Mutex<Generations>>;

impl Generations {
    pub(crate) fn begin_operation(&mut self) -> AppResult<String> {
        self.unclaimed
            .retain(|_, expires| *expires > std::time::Instant::now());
        if self.unclaimed.len() >= MAX_UNCLAIMED_OPERATIONS {
            return Err("Too many pending chat operations".into());
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.unclaimed
            .insert(id.clone(), std::time::Instant::now() + OPERATION_LIFETIME);
        Ok(id)
    }
    pub(crate) fn release_operation(&mut self, operation_id: &str) {
        self.unclaimed.remove(operation_id);
    }
    pub(crate) fn stop_operation(&mut self, id: &str, operation_id: &str) {
        self.release_operation(operation_id);
        if let Some(entry) = self
            .active
            .get(id)
            .filter(|entry| entry.operation_id.as_deref() == Some(operation_id))
        {
            let _ = entry.cancel.send(true);
        }
    }
    fn reserve(
        &mut self,
        id: &str,
        assistant_id: Option<&str>,
    ) -> AppResult<(watch::Receiver<bool>, watch::Sender<bool>)> {
        if self.deleting.contains_key(id) {
            return Err("Conversation is being deleted".into());
        }
        if assistant_id.is_some_and(|id| self.deleting_assistants.contains_key(id)) {
            return Err("Assistant is being deleted".into());
        }
        if self.active.contains_key(id) {
            return Err("A response is already generating in this conversation".into());
        }
        let (cancel, receiver) = watch::channel(false);
        let (finished, done) = watch::channel(false);
        self.active.insert(
            id.to_owned(),
            Entry {
                cancel,
                done,
                assistant_id: assistant_id.map(str::to_owned),
                phase: Phase::Preparing,
                operation_id: None,
            },
        );
        Ok((receiver, finished))
    }
    #[cfg(test)]
    fn register(&mut self, id: &str) -> AppResult<(watch::Receiver<bool>, watch::Sender<bool>)> {
        self.reserve(id, None)
    }
    #[cfg(test)]
    pub(crate) fn stop(&self, id: &str) {
        if let Some(entry) = self.active.get(id) {
            let _ = entry.cancel.send(true);
        }
    }
}

/// Owns one logical send from preflight through final persistence. Every error,
/// panic or cancelled worker drops this guard, releases the reservation and
/// wakes deletion waiters. No database/filesystem work belongs under its lock.
pub(crate) struct Reservation {
    generations: Coordination,
    id: String,
    pub(crate) cancel: watch::Receiver<bool>,
    finished: watch::Sender<bool>,
}
impl Reservation {
    pub(crate) fn claim(
        generations: &Coordination,
        id: &str,
        assistant: Option<&str>,
        operation_id: &str,
    ) -> AppResult<Self> {
        let mut state = generations.lock().map_err(|_| "Generation state failed")?;
        let expires = state.unclaimed.remove(operation_id).ok_or("Cancelled")?;
        if expires <= std::time::Instant::now() {
            return Err("Cancelled".into());
        }
        let (cancel, finished) = state.reserve(id, assistant)?;
        state
            .active
            .get_mut(id)
            .expect("new reservation")
            .operation_id = Some(operation_id.into());
        Ok(Self {
            generations: generations.clone(),
            id: id.into(),
            cancel,
            finished,
        })
    }
    pub(crate) fn id(&self) -> &str {
        &self.id
    }

    pub(crate) fn new(
        generations: &Coordination,
        id: &str,
        assistant: Option<&str>,
    ) -> AppResult<Self> {
        let (cancel, finished) = generations
            .lock()
            .map_err(|_| "Generation state failed")?
            .reserve(id, assistant)?;
        Ok(Self {
            generations: generations.clone(),
            id: id.into(),
            cancel,
            finished,
        })
    }
    pub(crate) fn check_cancelled(&self) -> AppResult<()> {
        if *self.cancel.borrow() {
            Err("Cancelled".into())
        } else {
            Ok(())
        }
    }
    pub(crate) fn activate(&self) -> AppResult<()> {
        let mut generations = self
            .generations
            .lock()
            .map_err(|_| "Generation state failed")?;
        self.check_cancelled()?;
        let entry = generations
            .active
            .get_mut(&self.id)
            .ok_or("Generation reservation was lost")?;
        if entry.phase != Phase::Preparing {
            return Err("Generation is already active".into());
        }
        entry.phase = Phase::Active;
        Ok(())
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut generations) = self.generations.lock() {
            generations.active.remove(&self.id);
        }
        let _ = self.finished.send(true);
    }
}

/// Deletion owns its exclusion marker even if the async command is dropped.
struct Deletion {
    generations: Coordination,
    ids: Vec<String>,
    assistant: Option<String>,
}
impl Deletion {
    fn begin(
        generations: &Coordination,
        ids: &[String],
        assistant: Option<&str>,
    ) -> AppResult<(Self, Vec<watch::Receiver<bool>>)> {
        let mut state = generations.lock().map_err(|_| "Generation state failed")?;
        for id in ids {
            *state.deleting.entry(id.clone()).or_default() += 1;
        }
        if let Some(id) = assistant {
            *state.deleting_assistants.entry(id.into()).or_default() += 1;
        }
        let mut waiting = Vec::new();
        for (id, entry) in &state.active {
            if ids.contains(id)
                || assistant.is_some_and(|a| entry.assistant_id.as_deref() == Some(a))
            {
                let _ = entry.cancel.send(true);
                waiting.push(entry.done.clone());
            }
        }
        Ok((
            Self {
                generations: generations.clone(),
                ids: ids.into(),
                assistant: assistant.map(str::to_owned),
            },
            waiting,
        ))
    }
}
impl Drop for Deletion {
    fn drop(&mut self) {
        fn release(markers: &mut HashMap<String, usize>, id: &str) {
            if let Some(count) = markers.get_mut(id) {
                *count -= 1;
                if *count == 0 {
                    markers.remove(id);
                }
            }
        }
        if let Ok(mut state) = self.generations.lock() {
            for id in &self.ids {
                release(&mut state.deleting, id);
            }
            if let Some(id) = &self.assistant {
                release(&mut state.deleting_assistants, id);
            }
        }
    }
}
async fn wait_for_preparation_and_generation(waiting: Vec<watch::Receiver<bool>>) {
    for mut done in waiting {
        while !*done.borrow() && done.changed().await.is_ok() {}
    }
}

pub(crate) async fn delete_after_cancellation(
    state: &AppState,
    ids: &[String],
    delete: impl FnOnce() -> AppResult<()>,
) -> AppResult<()> {
    let (_deletion, waiting) = Deletion::begin(&state.generations, ids, None)?;
    wait_for_preparation_and_generation(waiting).await;
    delete()
}

pub(crate) async fn delete_assistant_after_cancellation(
    state: &AppState,
    id: &str,
    delete: impl FnOnce() -> AppResult<()>,
) -> AppResult<()> {
    // The marker covers pending starts too, before their conversation exists in
    // SQLite. Enumerating persisted conversations under the mutex is unnecessary.
    let (_deletion, waiting) = Deletion::begin(&state.generations, &[], Some(id))?;
    wait_for_preparation_and_generation(waiting).await;
    delete()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attachments, db};
    use std::sync::{Arc, Mutex};
    use tokio::sync::oneshot;

    #[test]
    fn visual_policy_carries_artifact_authoring_contract_only_in_visual_mode() {
        let visual = RequestPolicy {
            study: false,
            visual: true,
        }
        .instructions();
        let lower = visual.to_lowercase();
        // Concepts, not prose: wording may be refined without breaking this.
        for concept in [
            "self-contained",
            "browser-native",
            "no network",
            "cdn",
            "fetch",
            "exactly one html fence",
            "inline inside its own html fence",
            "persistent",
            "identity",
            "hard-cutting",
            "requestanimationframe",
            "play/pause",
            "reset",
            "responsive",
            "resizeobserver",
            "prefers-reduced-motion",
            "keyboard",
            "colour alone",
            "visibilitychange",
            "native tools remain the default",
            "prefer native visual tools",
            "genuinely exceeds",
        ] {
            assert!(lower.contains(concept), "missing {concept}");
        }
        // Native surfaces stay preferred: the native routing precedes Artifacts.
        assert!(
            visual.find("render_explainer").unwrap() < visual.find("Artifact authoring").unwrap()
        );
        // Concise operational guidance, not a tutorial.
        assert!(ARTIFACT_VISUAL_GUIDANCE.len() < 4_000);
        // The contract is domain-neutral; worked examples belong in QA fixtures.
        assert!(!ARTIFACT_VISUAL_GUIDANCE.to_lowercase().contains("k-means"));
        for policy in [
            RequestPolicy::default(),
            RequestPolicy {
                study: true,
                visual: false,
            },
        ] {
            assert!(!policy.instructions().contains("Artifact authoring"));
        }
    }

    #[test]
    fn both_providers_receive_identical_visual_artifact_guidance() {
        let policy = RequestPolicy {
            study: false,
            visual: true,
        };
        let mut openai = serde_json::json!({"instructions": "Base"});
        let mut openrouter = serde_json::json!({"messages": [{"role": "user", "content": "x"}]});
        policy.apply("openai", &mut openai);
        policy.apply("openrouter", &mut openrouter);
        let guidance = ARTIFACT_VISUAL_GUIDANCE;
        assert!(openai["instructions"].as_str().unwrap().contains(guidance));
        assert_eq!(openrouter["messages"][0]["role"], "system");
        assert!(openrouter["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(guidance));
    }

    #[test]
    fn branch_guard_blocks_active_and_deleting_sources() {
        let generations = Arc::new(Mutex::new(Generations::default()));
        let source = Reservation::new(&generations, "source", None).unwrap();
        assert!(Reservation::new(&generations, "source", None).is_err());
        let independent = Reservation::new(&generations, "independent", None).unwrap();
        drop(source);
        generations
            .lock()
            .unwrap()
            .deleting
            .insert("source".into(), 1);
        assert!(Reservation::new(&generations, "source", None).is_err());
        drop(independent);
    }

    #[tokio::test]
    async fn deletion_waits_for_every_generation_and_blocks_new_sends() {
        let path = std::env::temp_dir().join(format!(
            "personal-chat-cancellation-{}.sqlite3",
            uuid::Uuid::new_v4()
        ));
        let database = db::open(&path).unwrap();
        let first = db::create_conversation(&database, None, Some(("openai", "test"))).unwrap();
        let second = db::create_conversation(&database, None, Some(("openai", "test"))).unwrap();
        let state = Arc::new(AppState {
            tools: std::sync::Arc::new(
                crate::tools::ToolRegistry::new(vec![]).expect("valid empty tool registry"),
            ),
            db: Arc::new(database),
            attachments: attachments::Store::new(path.with_extension("attachments")).unwrap(),
            client: reqwest::Client::new(),
            generations: Arc::new(Mutex::new(Generations::default())),
        });
        let mut workers = Vec::new();
        let mut releases = Vec::new();
        for id in [&first.id, &second.id] {
            let (mut cancel, finished) = state.generations.lock().unwrap().register(id).unwrap();
            let (observed, observed_rx) = oneshot::channel();
            let (release, release_rx) = oneshot::channel();
            workers.push((
                observed_rx,
                tauri::async_runtime::spawn(async move {
                    cancel.changed().await.unwrap();
                    assert!(*cancel.borrow());
                    observed.send(()).unwrap();
                    release_rx.await.unwrap();
                    finished.send(true).unwrap();
                }),
            ));
            releases.push(release);
        }
        let ids = vec![first.id.clone(), second.id.clone()];
        let deleting_state = state.clone();
        let deleting_ids = ids.clone();
        let deletion = tauri::async_runtime::spawn(async move {
            delete_after_cancellation(&deleting_state, &deleting_ids, || {
                for id in &deleting_ids {
                    db::delete_conversation(&deleting_state.db, id)?;
                }
                Ok(())
            })
            .await
        });
        for (observed, _) in &mut workers {
            observed.await.unwrap();
        }
        assert!(db::get_conversation(&state.db, &first.id).is_ok());
        assert!(db::get_conversation(&state.db, &second.id).is_ok());
        assert!(state
            .generations
            .lock()
            .unwrap()
            .register(&first.id)
            .is_err());
        for release in releases {
            release.send(()).unwrap();
        }
        deletion.await.unwrap().unwrap();
        for (_, worker) in workers {
            worker.await.unwrap();
        }
        assert!(db::get_conversation(&state.db, &first.id).is_err());
        assert!(db::get_conversation(&state.db, &second.id).is_err());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
#[path = "generation/generation_lifecycle_tests.rs"]
mod generation_lifecycle_tests;
