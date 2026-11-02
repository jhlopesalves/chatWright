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
            names.extend(["render_chart", "render_diagram"]);
        }
        names
    }
    pub fn instructions(self) -> String {
        let mut parts = Vec::new();
        if self.study {
            parts.push("Study mode: Build understanding incrementally. Use active recall and application when useful, explain when needed, and give feedback on the learner's attempts. Ask questions that test understanding without forcing a quiz into every response. Avoid revealing a full solution while the learner is attempting a task. Adapt difficulty to demonstrated understanding. Use present_learning_activity for useful structured questions, exercises or checkpoints; never include hidden solutions or grading keys.");
        }
        if self.visual {
            parts.push("Visual mode: Use a visual when it materially improves comprehension; prefer prose when clearer. Use render_chart for quantitative data and render_diagram for processes, relationships, hierarchy or ordered progression. Accompany visuals with enough prose to interpret them. Use these trusted tools rather than emitting HTML or SVG as a substitute. At most three charts/diagrams may be created per response.");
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

#[derive(Default)]
pub(crate) struct Generations {
    pub(crate) active: HashMap<String, (watch::Sender<bool>, watch::Receiver<bool>)>,
    pub(crate) deleting: HashMap<String, usize>,
    pub(crate) deleting_assistants: HashMap<String, usize>,
}

impl Generations {
    pub(crate) fn can_branch(&self, id: &str) -> AppResult<()> {
        if self.active.contains_key(id) || self.deleting.contains_key(id) {
            return Err("Wait for this conversation's response to finish before branching".into());
        }
        Ok(())
    }
    pub(crate) fn register(
        &mut self,
        id: &str,
    ) -> AppResult<(watch::Receiver<bool>, watch::Sender<bool>)> {
        if self.deleting.contains_key(id) {
            return Err("Conversation is being deleted".into());
        }
        if self.active.contains_key(id) {
            return Err("A response is already generating in this conversation".into());
        }
        let (cancel, receiver) = watch::channel(false);
        let (finished, done) = watch::channel(false);
        self.active.insert(id.to_owned(), (cancel, done));
        Ok((receiver, finished))
    }

    fn cancel_for_deletion(&mut self, ids: &[String]) -> Vec<watch::Receiver<bool>> {
        let mut waiting = Vec::new();
        for id in ids {
            *self.deleting.entry(id.clone()).or_default() += 1;
            if let Some((cancel, done)) = self.active.get(id) {
                let _ = cancel.send(true);
                waiting.push(done.clone());
            }
        }
        waiting
    }
}

pub(crate) async fn delete_after_cancellation(
    state: &AppState,
    ids: &[String],
    delete: impl FnOnce() -> AppResult<()>,
) -> AppResult<()> {
    let waiting = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?
        .cancel_for_deletion(ids);
    for mut done in waiting {
        while !*done.borrow() && done.changed().await.is_ok() {}
    }
    let result = delete();
    let mut generations = state
        .generations
        .lock()
        .map_err(|_| "Generation state failed".to_string())?;
    for id in ids {
        if let Some(count) = generations.deleting.get_mut(id) {
            *count -= 1;
            if *count == 0 {
                generations.deleting.remove(id);
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{attachments, db};
    use std::sync::{Arc, Mutex};
    use tokio::sync::oneshot;

    #[test]
    fn branch_guard_blocks_active_and_deleting_sources() {
        let mut generations = Generations::default();
        assert!(generations.can_branch("source").is_ok());
        let (_cancel, _done) = generations.register("source").unwrap();
        assert!(generations
            .can_branch("source")
            .unwrap_err()
            .contains("finish"));
        assert!(generations.can_branch("independent").is_ok());
        generations.active.remove("source");
        generations.deleting.insert("source".into(), 1);
        assert!(generations.can_branch("source").is_err());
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
