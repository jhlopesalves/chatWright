//! Three bounded explanatory structures, deliberately not a presentation DSL.
use super::{identifier, optional, text, VisualRole};
use crate::db::AppResult;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SequenceItem {
    pub id: String,
    pub label: String,
    pub index_label: Option<String>,
    pub detail: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SequencePointer {
    pub label: String,
    pub target_id: String,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SequenceRange {
    pub start_id: String,
    pub end_id: String,
    pub label: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemOverride {
    pub id: String,
    pub role: Option<VisualRole>,
    pub detail: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SequenceStep {
    pub title: String,
    pub explanation: Option<String>,
    pub item_overrides: Vec<ItemOverride>,
    pub pointers: Vec<SequencePointer>,
    pub ranges: Vec<SequenceRange>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualItem {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonPanel {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub items: Vec<VisualItem>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateLane {
    pub id: String,
    pub label: String,
    pub items: Vec<VisualItem>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateConnection {
    pub from_id: String,
    pub to_id: String,
    pub label: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateOverride {
    pub id: String,
    pub role: Option<VisualRole>,
    pub detail: Option<String>,
    pub hidden: Option<bool>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StateStep {
    pub title: String,
    pub explanation: Option<String>,
    pub item_overrides: Vec<StateOverride>,
    pub connections: Vec<StateConnection>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExplainerSpec {
    Sequence {
        title: String,
        description: Option<String>,
        items: Vec<SequenceItem>,
        steps: Vec<SequenceStep>,
    },
    Comparison {
        title: String,
        description: Option<String>,
        panels: Vec<ComparisonPanel>,
    },
    StateBoard {
        title: String,
        description: Option<String>,
        lanes: Vec<StateLane>,
        steps: Vec<StateStep>,
    },
}
fn count(n: usize, min: usize, max: usize) -> AppResult<()> {
    if !(min..=max).contains(&n) {
        return Err(format!(
            "Explainer collection must contain {min}–{max} entries."
        ));
    }
    Ok(())
}
fn unique<'a>(ids: &mut HashSet<&'a str>, id: &'a str) -> AppResult<()> {
    identifier(id)?;
    if !ids.insert(id) {
        return Err("Explainer identifiers must be unique across the explainer.".into());
    }
    Ok(())
}
fn reference(ids: &HashSet<&str>, id: &str) -> AppResult<()> {
    if !ids.contains(id) {
        return Err("This explainer references an unknown item.".into());
    }
    Ok(())
}
fn common(title: &str, description: &Option<String>) -> AppResult<()> {
    text(title, 160)?;
    optional(description, 1000)
}
fn item(item: &VisualItem) -> AppResult<()> {
    text(&item.label, 200)?;
    optional(&item.detail, 500)
}
impl ExplainerSpec {
    pub(super) fn validate(&self) -> AppResult<()> {
        match self {
            Self::Sequence {
                title,
                description,
                items,
                steps,
            } => {
                common(title, description)?;
                count(items.len(), 1, 60)?;
                count(steps.len(), 1, 40)?;
                let mut ids = HashSet::new();
                for item in items {
                    unique(&mut ids, &item.id)?;
                    text(&item.label, 200)?;
                    optional(&item.index_label, 80)?;
                    optional(&item.detail, 500)?;
                }
                let positions: HashMap<_, _> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| (item.id.as_str(), i))
                    .collect();
                for step in steps {
                    common(&step.title, &step.explanation)?;
                    count(step.item_overrides.len(), 0, items.len())?;
                    count(step.pointers.len(), 0, 6)?;
                    count(step.ranges.len(), 0, 6)?;
                    let mut overrides = HashSet::new();
                    for change in &step.item_overrides {
                        reference(&ids, &change.id)?;
                        unique(&mut overrides, &change.id)?;
                        optional(&change.detail, 500)?;
                    }
                    for pointer in &step.pointers {
                        reference(&ids, &pointer.target_id)?;
                        text(&pointer.label, 200)?;
                    }
                    for range in &step.ranges {
                        reference(&ids, &range.start_id)?;
                        reference(&ids, &range.end_id)?;
                        optional(&range.label, 200)?;
                        if positions[range.start_id.as_str()] > positions[range.end_id.as_str()] {
                            return Err(
                                "Explainer ranges must follow item order (inclusive endpoints)."
                                    .into(),
                            );
                        }
                    }
                }
            }
            Self::Comparison {
                title,
                description,
                panels,
            } => {
                common(title, description)?;
                count(panels.len(), 2, 4)?;
                let mut ids = HashSet::new();
                for panel in panels {
                    unique(&mut ids, &panel.id)?;
                    common(&panel.title, &panel.description)?;
                    count(panel.items.len(), 1, 20)?;
                    for entry in &panel.items {
                        unique(&mut ids, &entry.id)?;
                        item(entry)?;
                    }
                }
            }
            Self::StateBoard {
                title,
                description,
                lanes,
                steps,
            } => {
                common(title, description)?;
                count(lanes.len(), 1, 6)?;
                count(steps.len(), 1, 30)?;
                count(lanes.iter().map(|l| l.items.len()).sum(), 1, 50)?;
                let mut ids = HashSet::new();
                let mut item_ids = HashSet::new();
                for lane in lanes {
                    unique(&mut ids, &lane.id)?;
                    text(&lane.label, 200)?;
                    for entry in &lane.items {
                        unique(&mut ids, &entry.id)?;
                        item_ids.insert(entry.id.as_str());
                        item(entry)?;
                    }
                }
                for step in steps {
                    common(&step.title, &step.explanation)?;
                    count(step.item_overrides.len(), 0, item_ids.len())?;
                    count(step.connections.len(), 0, 50)?;
                    let mut overrides = HashSet::new();
                    for change in &step.item_overrides {
                        reference(&item_ids, &change.id)?;
                        unique(&mut overrides, &change.id)?;
                        optional(&change.detail, 500)?;
                    }
                    for edge in &step.connections {
                        reference(&item_ids, &edge.from_id)?;
                        reference(&item_ids, &edge.to_id)?;
                        optional(&edge.label, 200)?;
                    }
                }
            }
        }
        Ok(())
    }
}
