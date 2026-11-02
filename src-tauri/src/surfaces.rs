//! Bounded semantic response data. These types never contain presentation code.
use crate::db::AppResult;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

mod explainer;
pub use explainer::ExplainerSpec;

/// Semantic intent only; the client owns all theme and presentation decisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualRole {
    #[default]
    Neutral,
    Active,
    Selected,
    Range,
    Source,
    Target,
    Success,
    Warning,
    Muted,
}

pub const MAX_SURFACE_BYTES: usize = 256 * 1024;
pub const MAX_VISUALS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKind {
    Chart,
    Diagram,
    Explainer,
    LearningActivity,
}
impl SurfaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Chart => "chart",
            Self::Diagram => "diagram",
            Self::Explainer => "explainer",
            Self::LearningActivity => "learning_activity",
        }
    }
    pub fn tool(self) -> &'static str {
        match self {
            Self::Chart => "render_chart",
            Self::Diagram => "render_diagram",
            Self::Explainer => "render_explainer",
            Self::LearningActivity => "present_learning_activity",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AxisValue {
    Text(String),
    Number(f64),
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChartType {
    Bar,
    Line,
    Scatter,
    Pie,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueFormat {
    Raw,
    Integer,
    Compact,
    Percent,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChartSeries {
    pub label: String,
    pub value_format: ValueFormat,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartRow {
    pub x: AxisValue,
    pub values: Vec<Option<f64>>,
}
/// Values map positionally to named series. This avoids arbitrary object keys
/// and keeps the same self-contained strict schema for both provider adapters.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChartSpec {
    pub r#type: ChartType,
    pub title: String,
    pub description: Option<String>,
    pub x_label: Option<String>,
    pub series: Vec<ChartSeries>,
    pub data: Vec<ChartRow>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagramNode {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiagramEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineEvent {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    pub order: f64,
    pub role: Option<VisualRole>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum DiagramSpec {
    Flow {
        title: String,
        description: Option<String>,
        nodes: Vec<DiagramNode>,
        edges: Vec<DiagramEdge>,
    },
    Hierarchy {
        title: String,
        description: Option<String>,
        nodes: Vec<DiagramNode>,
        edges: Vec<DiagramEdge>,
    },
    Timeline {
        title: String,
        description: Option<String>,
        events: Vec<TimelineEvent>,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Question,
    Exercise,
    Checkpoint,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "answerType", rename_all = "snake_case", deny_unknown_fields)]
pub enum LearningActivity {
    ShortText {
        kind: ActivityKind,
        title: String,
        prompt: String,
        hints: Vec<String>,
    },
    MultipleChoice {
        kind: ActivityKind,
        title: String,
        prompt: String,
        choices: Vec<Choice>,
        hints: Vec<String>,
    },
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum SurfacePayload {
    Chart(ChartSpec),
    Diagram(DiagramSpec),
    Explainer(ExplainerSpec),
    LearningActivity(LearningActivity),
}
impl SurfacePayload {
    pub fn parse(kind: SurfaceKind, raw: &str) -> AppResult<Self> {
        if raw.len() > MAX_SURFACE_BYTES {
            return Err("This surface is too large.".into());
        }
        let malformed = || "This surface contains invalid or unsupported fields.".to_owned();
        let payload = match kind {
            SurfaceKind::Chart => Self::Chart(serde_json::from_str(raw).map_err(|_| malformed())?),
            SurfaceKind::Diagram => {
                Self::Diagram(serde_json::from_str(raw).map_err(|_| malformed())?)
            }
            SurfaceKind::Explainer => {
                Self::Explainer(serde_json::from_str(raw).map_err(|_| malformed())?)
            }
            SurfaceKind::LearningActivity => {
                if raw.len() > 64 * 1024 {
                    return Err("This learning activity is too large.".into());
                }
                Self::LearningActivity(serde_json::from_str(raw).map_err(|_| malformed())?)
            }
        };
        payload.validate()?;
        Ok(payload)
    }
    pub fn validate(&self) -> AppResult<()> {
        match self {
            Self::Chart(s) => s.validate(),
            Self::Diagram(s) => s.validate(),
            Self::Explainer(s) => s.validate(),
            Self::LearningActivity(s) => s.validate(),
        }
    }
    pub fn kind(&self) -> SurfaceKind {
        match self {
            Self::Chart(_) => SurfaceKind::Chart,
            Self::Diagram(_) => SurfaceKind::Diagram,
            Self::Explainer(_) => SurfaceKind::Explainer,
            Self::LearningActivity(_) => SurfaceKind::LearningActivity,
        }
    }
    pub fn json(&self) -> String {
        match self {
            Self::Chart(s) => serde_json::to_string(s),
            Self::Diagram(s) => serde_json::to_string(s),
            Self::Explainer(s) => serde_json::to_string(s),
            Self::LearningActivity(s) => serde_json::to_string(s),
        }
        .expect("validated serialisable surface")
    }
}
fn text(value: &str, max: usize) -> AppResult<()> {
    if value.trim().is_empty() || value.chars().count() > max {
        Err(format!("Surface text must contain 1–{max} characters."))
    } else {
        Ok(())
    }
}
fn optional(value: &Option<String>, max: usize) -> AppResult<()> {
    if let Some(value) = value {
        text(value, max)?;
    }
    Ok(())
}
fn identifier(value: &str) -> AppResult<()> {
    text(value, 80)?;
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(
            "Surface identifiers must use letters, numbers, underscores or hyphens.".into(),
        );
    }
    Ok(())
}
impl ChartSpec {
    fn validate(&self) -> AppResult<()> {
        text(&self.title, 160)?;
        optional(&self.description, 1000)?;
        optional(&self.x_label, 160)?;
        if self.data.is_empty() || self.data.len() > 250 {
            return Err("A chart needs 1–250 data rows.".into());
        }
        if self.series.is_empty() || self.series.len() > 6 {
            return Err("A chart needs 1–6 series.".into());
        }
        let mut labels = BTreeSet::new();
        for series in &self.series {
            text(&series.label, 80)?;
            if !labels.insert(&series.label) {
                return Err("Chart series labels must be distinct.".into());
            }
        }
        let mut points = 0;
        let mut pie_total = 0.0;
        for row in &self.data {
            match &row.x {
                AxisValue::Text(label) => {
                    text(label, 200)?;
                    if self.r#type == ChartType::Scatter {
                        return Err("Scatter charts require numeric x values.".into());
                    }
                }
                AxisValue::Number(n) if !n.is_finite() => {
                    return Err("Chart numbers must be finite.".into())
                }
                _ => {}
            }
            if row.values.len() != self.series.len() {
                return Err("Each chart row must supply one value per series.".into());
            }
            for value in &row.values {
                if let Some(n) = value {
                    if !n.is_finite() {
                        return Err("Chart numbers must be finite.".into());
                    }
                    points += 1;
                }
                if self.r#type == ChartType::Pie {
                    let n = value
                        .filter(|n| *n >= 0.0)
                        .ok_or("Pie values must be nonnegative numbers.")?;
                    pie_total += n;
                }
            }
        }
        if points == 0 || points > 250 {
            return Err("A chart needs 1–250 plotted values in total.".into());
        }
        if self.r#type == ChartType::Pie
            && (self.series.len() != 1 || pie_total <= 0.0 || !pie_total.is_finite())
        {
            return Err("A pie chart needs one series with a positive finite total.".into());
        }
        Ok(())
    }
}
impl DiagramSpec {
    fn validate(&self) -> AppResult<()> {
        match self {
            Self::Flow {
                title,
                description,
                nodes,
                edges,
            }
            | Self::Hierarchy {
                title,
                description,
                nodes,
                edges,
            } => {
                text(title, 160)?;
                optional(description, 500)?;
                if nodes.is_empty() || nodes.len() > 40 || edges.len() > 80 {
                    return Err("A diagram supports 1–40 nodes and at most 80 edges.".into());
                }
                let mut ids = HashSet::new();
                for node in nodes {
                    identifier(&node.id)?;
                    text(&node.label, 160)?;
                    optional(&node.description, 500)?;
                    if !ids.insert(node.id.as_str()) {
                        return Err("This diagram contains a duplicate node.".into());
                    }
                }
                for edge in edges {
                    if !ids.contains(edge.from.as_str()) || !ids.contains(edge.to.as_str()) {
                        return Err("This diagram references an unknown node.".into());
                    }
                    optional(&edge.label, 160)?;
                }
                if matches!(self, Self::Hierarchy { .. }) {
                    let mut remaining = ids;
                    while !remaining.is_empty() {
                        let roots: Vec<_> = remaining
                            .iter()
                            .copied()
                            .filter(|id| {
                                !edges
                                    .iter()
                                    .any(|e| e.to == *id && remaining.contains(e.from.as_str()))
                            })
                            .collect();
                        if roots.is_empty() {
                            return Err("A hierarchy cannot contain a cycle.".into());
                        }
                        for root in roots {
                            remaining.remove(root);
                        }
                    }
                }
            }
            Self::Timeline {
                title,
                description,
                events,
            } => {
                text(title, 160)?;
                optional(description, 500)?;
                if events.is_empty() || events.len() > 40 {
                    return Err("A timeline needs 1–40 events.".into());
                }
                let mut ids = HashSet::new();
                for event in events {
                    identifier(&event.id)?;
                    text(&event.label, 160)?;
                    optional(&event.detail, 500)?;
                    if !event.order.is_finite() || !ids.insert(&event.id) {
                        return Err(
                            "Timeline events need distinct identifiers and finite order values."
                                .into(),
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
impl LearningActivity {
    fn validate(&self) -> AppResult<()> {
        let (title, prompt, hints) = match self {
            Self::ShortText {
                title,
                prompt,
                hints,
                ..
            } => (title, prompt, hints),
            Self::MultipleChoice {
                title,
                prompt,
                hints,
                choices,
                ..
            } => {
                if !(2..=6).contains(&choices.len()) {
                    return Err("An activity needs 2–6 choices.".into());
                }
                let mut ids = HashSet::new();
                for choice in choices {
                    identifier(&choice.id)?;
                    text(&choice.label, 500)?;
                    if !ids.insert(&choice.id) {
                        return Err("Activity choice identifiers must be distinct.".into());
                    }
                }
                (title, prompt, hints)
            }
        };
        text(title, 160)?;
        text(prompt, 4000)?;
        if hints.len() > 3 {
            return Err("An activity supports at most three hints.".into());
        }
        for hint in hints {
            text(hint, 1000)?;
        }
        Ok(())
    }
}
