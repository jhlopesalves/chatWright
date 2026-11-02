//! Production renderers use the existing bounded, cancellable function registry.
use crate::{
    db::{self, AppResult, Db},
    surfaces::{SurfaceKind, SurfacePayload},
    tools::{ToolContext, ToolDefinition, ToolExecutor, ToolFuture, ToolRegistry},
};
use serde_json::{json, Value};
use std::sync::Arc;

struct Renderer {
    db: Arc<Db>,
    kind: SurfaceKind,
}
impl ToolExecutor for Renderer {
    fn execute<'a>(&'a self, arguments: &'a Value, context: &'a ToolContext) -> ToolFuture<'a> {
        Box::pin(async move {
            context.check_cancelled()?;
            let payload = SurfacePayload::parse(self.kind, &arguments["spec"].to_string())?;
            let run = context
                .run_id
                .as_deref()
                .ok_or("Surface creation requires a tool run.")?;
            let id = db::create_surface(&self.db, &context.message_id, run, &payload)?;
            Ok(json!({"surfaceId":id,"kind":self.kind.as_str(),"status":"created"}))
        })
    }
}
fn object(properties: Value) -> Value {
    let required: Vec<_> = properties
        .as_object()
        .expect("schema properties")
        .keys()
        .cloned()
        .collect();
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
fn array(items: Value) -> Value {
    json!({"type":"array","items":items})
}
fn string() -> Value {
    json!({"type":"string"})
}
fn nullable_string() -> Value {
    json!({"type":["string","null"]})
}
fn role() -> Value {
    json!({"type":["string","null"],"enum":["neutral","active","selected","range","source","target","success","warning","muted",null]})
}
fn explainer_schema() -> Value {
    let item =
        object(json!({"id":string(),"label":string(),"detail":nullable_string(),"role":role()}));
    let change = object(json!({"id":string(),"role":role(),"detail":nullable_string()}));
    let sequence = object(json!({
        "type":{"type":"string","enum":["sequence"]},"title":string(),"description":nullable_string(),
        "items":array(object(json!({"id":string(),"label":string(),"indexLabel":nullable_string(),"detail":nullable_string(),"role":role()}))),
        "steps":array(object(json!({"title":string(),"explanation":nullable_string(),
            "itemOverrides":array(change),
            "pointers":array(object(json!({"label":string(),"targetId":string(),"role":role()}))),
            "ranges":array(object(json!({"startId":string(),"endId":string(),"label":nullable_string(),"role":role()})))
        })))
    }));
    let comparison = object(json!({
        "type":{"type":"string","enum":["comparison"]},"title":string(),"description":nullable_string(),
        "panels":array(object(json!({"id":string(),"title":string(),"description":nullable_string(),"items":array(item.clone())})))
    }));
    let board = object(json!({
        "type":{"type":"string","enum":["state_board"]},"title":string(),"description":nullable_string(),
        "lanes":array(object(json!({"id":string(),"label":string(),"items":array(item)}))),
        "steps":array(object(json!({"title":string(),"explanation":nullable_string(),
            "itemOverrides":array(object(json!({"id":string(),"role":role(),"detail":nullable_string(),"hidden":{"type":["boolean","null"]}}))),
            "connections":array(object(json!({"fromId":string(),"toId":string(),"label":nullable_string(),"role":role()})))
        })))
    }));
    json!({"anyOf":[sequence,comparison,board]})
}
pub fn definitions() -> Vec<ToolDefinition> {
    let chart = object(json!({
        "type":{"type":"string","enum":["bar","line","scatter","pie"]},
        "title":string(),"description":nullable_string(),"xLabel":nullable_string(),
        "series":array(object(json!({"label":string(),"valueFormat":{"type":"string","enum":["raw","integer","compact","percent"]}}))),
        "data":array(object(json!({"x":{"type":["string","number"]},"values":array(json!({"type":["number","null"]}))})))
    }));
    let graph = object(json!({
        "type":{"type":"string","enum":["flow","hierarchy"]},"title":string(),"description":nullable_string(),
        "nodes":array(object(json!({"id":string(),"label":string(),"description":nullable_string(),"role":role()}))),
        "edges":array(object(json!({"from":string(),"to":string(),"label":nullable_string(),"role":role()})))
    }));
    let timeline = object(json!({
        "type":{"type":"string","enum":["timeline"]},"title":string(),"description":nullable_string(),
        "events":array(object(json!({"id":string(),"label":string(),"detail":nullable_string(),"order":{"type":"number"},"role":role()})))
    }));
    let activity = |multiple: bool| {
        let mut fields = json!({"kind":{"type":"string","enum":["question","exercise","checkpoint"]},"title":string(),"prompt":string(),"answerType":{"type":"string","enum":[if multiple {"multiple_choice"} else {"short_text"}]},"hints":array(string())});
        if multiple {
            fields["choices"] = array(object(json!({"id":string(),"label":string()})));
        }
        object(fields)
    };
    [
        (SurfaceKind::Chart, "Create a native chart from semantic data. At most 250 rows, 250 non-null values total, 6 distinct series; each row's values map positionally to series. Scatter requires numeric x. Pie uses one nonnegative series with positive total. Labels <=200 characters, title <=160, description <=1000. Null description/xLabel omit them. Do not invent or silently transform data.", chart),
        (SurfaceKind::Diagram, "Create a native graph-like flow, hierarchy or actual ordered timeline. For arrays, slices, indexed collections, before/after and memory or algorithm state use render_explainer instead. Optional semantic roles default to neutral; never supply colours or styles. At most 40 nodes/events, 80 edges; identifiers must be distinct ASCII letters/numbers/underscore/hyphen, <=80 characters. Edges must reference nodes. Hierarchies cannot cycle; flows may. Labels <=160, descriptions/details <=500. Timeline order is numeric and need not be a date. Personal Chat owns layout.", json!({"anyOf":[graph,timeline]})),
        (SurfaceKind::Explainer, "Create an interactive native visual explanation: sequence for arrays/vectors/tokens, indexes, slices/ranges and iteration; comparison for before/after or conceptual contrasts; state_board for variable bindings, memory/ownership models and changing algorithm state. Personal Chat provides semantic colour, step controls, pointer/range rendering and responsive layout; supply no HTML/SVG/CSS/JS, URLs, coordinates or presentation fields. Title <=160, description/explanation <=1000, labels <=200, detail <=500, indexLabel <=80. IDs: distinct ASCII letters/numbers/underscore/hyphen <=80; all references must name items. Sequence: 1–60 items, 1–40 steps, <=6 pointers and <=6 ranges/step, <=1 override/item/step; ranges use inclusive endpoints in item order (Rust 1..4 spans items 1 through 3). Comparison: 2–4 panels, 1–20 items/panel. State board: 1–6 lanes, 1–50 items total, 1–30 steps, <=50 connections/step, <=1 override/item/step. Panel/lane/item IDs unique across each explainer. Null role/detail preserve the base value in overrides; hidden null/false shows an item. Each step is a full snapshot over the base, not cumulative. Maximum three visual surfaces total per response.", explainer_schema()),
        (SurfaceKind::LearningActivity, "Present a question, exercise or checkpoint for a learner to answer. Title <=160, prompt <=4000 characters. Short text has no choices; multiple choice needs 2–6 distinct choices with <=500-character labels. Include 0–3 progressive hints, each <=1000 characters. Never include a correct answer, hidden solution, grading key or private reasoning.", json!({"anyOf":[activity(false),activity(true)]})),
    ].into_iter().map(|(kind, description, schema)| ToolDefinition { name: kind.tool().into(), description: description.into(), input_schema: object(json!({"spec":schema})) }).collect()
}
pub fn registry(db: Arc<Db>) -> AppResult<ToolRegistry> {
    let entries = definitions()
        .into_iter()
        .zip([
            SurfaceKind::Chart,
            SurfaceKind::Diagram,
            SurfaceKind::Explainer,
            SurfaceKind::LearningActivity,
        ])
        .map(|(definition, kind)| {
            (
                definition,
                Arc::new(Renderer {
                    db: db.clone(),
                    kind,
                }) as Arc<dyn ToolExecutor>,
            )
        })
        .collect();
    ToolRegistry::new(entries)
}
