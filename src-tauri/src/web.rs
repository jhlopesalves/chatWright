//! Bounded web provenance. Provider pages and raw response bodies never enter
//! this domain; only safe source metadata, citation associations and accounting do.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::{AppResult, Model};

pub const VERIFIED_AT: &str = "2026-10-04";
pub const OPENAI_PRICING_URL: &str = "https://developers.openai.com/api/docs/pricing";
pub const OPENROUTER_SEARCH_URL: &str =
    "https://openrouter.ai/docs/guides/features/server-tools/web-search";
pub const OPENROUTER_FETCH_URL: &str =
    "https://openrouter.ai/docs/guides/features/server-tools/web-fetch";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebSettings {
    pub openrouter_search_engine: String,
    #[serde(rename = "maxWebToolCalls")]
    pub max_tool_calls: i64,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            openrouter_search_engine: "auto".into(),
            max_tool_calls: 3,
        }
    }
}

impl WebSettings {
    pub fn validate(&self) -> AppResult<()> {
        if !["auto", "native", "exa", "parallel", "perplexity"]
            .contains(&self.openrouter_search_engine.as_str())
        {
            return Err("Choose a supported OpenRouter web search engine".into());
        }
        if ![1, 3, 5].contains(&self.max_tool_calls) {
            return Err("Maximum web tool calls must be 1, 3 or 5".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebSource {
    /// Request-local identity; branches copy it into their own message namespace.
    pub id: String,
    pub url: String,
    pub title: String,
    pub position: i64,
    pub cited: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Citation {
    pub source_id: String,
    /// Half-open offsets into the exact stored Markdown, in Unicode scalar values.
    /// Missing positions retain the source association without guessing a span.
    pub start_index: Option<i64>,
    pub end_index: Option<i64>,
    pub position: i64,
    pub index_unit: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebActivity {
    pub provider_id: String,
    pub action: String,
    pub engine: Option<String>,
    pub query: Option<String>,
    pub url: Option<String>,
    pub tool_call_id: Option<String>,
    pub sequence: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebCost {
    pub reported_cost_usd: Option<f64>,
    pub estimated_cost_usd: Option<f64>,
    pub cost_source: Option<String>,
    pub included_in_reported_total: bool,
    /// A missing split, incomplete tool usage or unsupported pricing dimension.
    pub unknown: bool,
    pub pricing_snapshot: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WebResult {
    pub enabled: bool,
    pub used: bool,
    pub sources: Vec<WebSource>,
    pub citations: Vec<Citation>,
    pub activity: Vec<WebActivity>,
    pub search_calls: Option<i64>,
    pub fetch_calls: Option<i64>,
    pub warning: Option<String>,
    pub cost: WebCost,
}

pub fn supports_web(model: Option<&Model>) -> bool {
    model.is_some_and(|m| m.metadata["web"]["supportsWebSearch"] == true)
}

pub fn validate_mode(mode: &str, model: Option<&Model>) -> AppResult<()> {
    match mode {
        "off" => Ok(()),
        "auto" if supports_web(model) => Ok(()),
        "auto" => Err(
            "Web unavailable for this model/route. Choose a model with verified web tool support."
                .into(),
        ),
        _ => Err("Web mode must be Off or Auto".into()),
    }
}

/// Validate untrusted provider links without fetching them or changing their query.
pub fn safe_url(raw: &str) -> Option<String> {
    if raw.len() > 8192 || raw.chars().any(char::is_control) {
        return None;
    }
    let raw = raw.trim();
    let parsed = reqwest::Url::parse(raw).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    Some(raw.to_owned())
}

impl WebResult {
    pub fn warn(&mut self) {
        self.warning = Some("The response included invalid or ambiguous citation metadata. The answer and valid sources were preserved; that inline citation could not be placed safely.".into());
    }

    pub fn source(&mut self, raw_url: &str, title: Option<&str>, cited: bool) -> Option<String> {
        let Some(url) = safe_url(raw_url) else {
            self.warn();
            return None;
        };
        let title = title
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(|title| title.chars().take(1000).collect::<String>());
        if let Some(source) = self.sources.iter_mut().find(|source| source.url == url) {
            source.cited |= cited;
            if let Some(title) = title {
                // A citation title is usually more specific than a consulted URL.
                source.title = title;
            }
            return Some(source.id.clone());
        }
        if self.sources.len() >= 250 {
            self.warn();
            return None;
        }
        let id = format!("s{}", self.sources.len() + 1);
        let fallback = reqwest::Url::parse(&url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| url.clone());
        self.sources.push(WebSource {
            id: id.clone(),
            url,
            title: title.unwrap_or(fallback),
            position: self.sources.len() as i64,
            cited,
        });
        Some(id)
    }

    pub fn citation(&mut self, annotation: &Value, text: &str, base: i64) {
        if self.citations.len() >= 1000 {
            self.warn();
            return;
        }
        let annotation = annotation.get("url_citation").unwrap_or(annotation);
        let Some(url) = annotation["url"].as_str() else {
            self.warn();
            return;
        };
        let Some(source_id) = self.source(url, annotation["title"].as_str(), true) else {
            return;
        };
        let span = normalise_span(
            text,
            annotation["start_index"].as_u64(),
            annotation["end_index"].as_u64(),
        );
        if span.is_none() {
            self.warn();
        }
        let citation = Citation {
            source_id,
            start_index: span.map(|(start, _)| start + base),
            end_index: span.map(|(_, end)| end + base),
            position: self.citations.len() as i64,
            index_unit: "unicode-scalar".into(),
        };
        if !self.citations.iter().any(|existing| {
            existing.source_id == citation.source_id
                && existing.start_index == citation.start_index
                && existing.end_index == citation.end_index
        }) {
            self.citations.push(citation);
        }
        self.used = true;
    }
}

/// The provider docs describe "character" indices without promising an encoding.
/// Accept spans only when common encodings agree, or exactly one candidate is a
/// recognisable provider citation marker. Ambiguous prose association is omitted.
pub fn normalise_span(text: &str, start: Option<u64>, end: Option<u64>) -> Option<(i64, i64)> {
    let start = usize::try_from(start?).ok()?;
    let end = usize::try_from(end?).ok()?;
    if start >= end {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut candidates = Vec::new();
    if end <= chars.len() {
        candidates.push((start, end));
    }
    if text.get(start..end).is_some() {
        candidates.push((text[..start].chars().count(), text[..end].chars().count()));
    }
    let utf16_boundary = |target: usize| {
        let mut units = 0;
        if target == 0 {
            return Some(0);
        }
        for (index, character) in chars.iter().enumerate() {
            units += character.len_utf16();
            if units == target {
                return Some(index + 1);
            }
            if units > target {
                return None;
            }
        }
        None
    };
    if let (Some(start), Some(end)) = (utf16_boundary(start), utf16_boundary(end)) {
        candidates.push((start, end));
    }
    candidates.sort_unstable();
    candidates.dedup();
    let selected = if candidates.len() == 1 {
        candidates[0]
    } else {
        let marker_candidates: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|(start, end)| {
                let span: String = chars[*start..*end].iter().collect();
                (span.starts_with('【') && span.ends_with('】'))
                    || (span.starts_with('\u{e200}') && span.ends_with('\u{e201}'))
                    || (span.starts_with('[')
                        && span.ends_with(']')
                        && span[1..span.len() - 1].chars().all(|c| c.is_ascii_digit()))
            })
            .collect();
        if marker_candidates.len() != 1 {
            return None;
        }
        marker_candidates[0]
    };
    Some((selected.0 as i64, selected.1 as i64))
}

/// Pricing is frozen into each request's provenance, never scraped at runtime.
pub fn pricing_snapshot(provider: &str, engine: Option<&str>) -> Value {
    json!({"providerId":provider,"tool":"web_search","verifiedAt":VERIFIED_AT,
        "sourceUrl":if provider == "openai" {OPENAI_PRICING_URL} else {OPENROUTER_SEARCH_URL},
        "engine":engine,"mode":match engine {Some("exa")=>Some("auto"),Some("parallel")=>Some("basic"),_=>None},"searchCallUsd":match (provider,engine) {
            ("openai",_) => Some(0.01),
            ("openrouter",Some("exa")) => Some(0.007),
            ("openrouter",Some("parallel" | "perplexity")) => Some(0.005),
            _ => None,
        },"resultsPerSearch":if provider == "openrouter" {Some(5)} else {None},
        "searchContextSize":if provider == "openai" {Some("low")} else {None},
        "fetchEngine":if provider == "openrouter" {Some("openrouter")} else {None},
        "fetchCallUsd":if provider == "openrouter" {Some(0.0)} else {None},
        "fetchSourceUrl":if provider == "openrouter" {Some(OPENROUTER_FETCH_URL)} else {None},
        "searchContentTokens":"ordinary provider input usage; never added twice",
        "fixedInputBlockModels":if provider == "openai" {json!(["gpt-4o-mini","gpt-4.1-mini"])} else {json!([])}})
}

pub fn from_request(provider: &str, body: &Value) -> WebResult {
    let enabled = body["tools"].as_array().is_some_and(|tools| {
        tools.iter().any(|tool| {
            matches!(
                tool["type"].as_str(),
                Some("web_search" | "openrouter:web_search")
            )
        })
    });
    let engine = body["tools"].as_array().and_then(|tools| {
        tools
            .iter()
            .find(|tool| tool["type"] == "openrouter:web_search")?
            .pointer("/parameters/engine")?
            .as_str()
    });
    let mut snapshot = enabled.then(|| pricing_snapshot(provider, engine));
    if let Some(snapshot) = snapshot.as_mut() {
        snapshot["maxToolCalls"] = body["max_tool_calls"].clone();
    }
    WebResult {
        enabled,
        search_calls: enabled.then_some(0),
        fetch_calls: enabled.then_some(0),
        cost: WebCost {
            pricing_snapshot: snapshot,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_bounded_and_urls_are_external_only() {
        assert!(WebSettings::default().validate().is_ok());
        for budget in [0, 2, 100] {
            assert!(WebSettings {
                max_tool_calls: budget,
                ..Default::default()
            }
            .validate()
            .is_err());
        }
        for url in [
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///tmp/file",
            "https://u:p@example.com",
            "https://example.com/\n",
        ] {
            assert!(safe_url(url).is_none(), "{url}");
        }
        assert_eq!(
            safe_url("https://example.com/a?x=1#part").as_deref(),
            Some("https://example.com/a?x=1#part")
        );
    }

    #[test]
    fn pricing_snapshot_records_only_supported_result_controls() {
        let direct = pricing_snapshot("openai", None);
        assert!(direct["resultsPerSearch"].is_null());
        assert_eq!(direct["searchContextSize"], "low");
        let router = pricing_snapshot("openrouter", Some("exa"));
        assert_eq!(router["resultsPerSearch"], 5);
        assert!(router["searchContextSize"].is_null());
    }

    #[test]
    fn sources_deduplicate_but_citation_spans_remain_distinct() {
        let mut web = WebResult::default();
        for (start, end) in [(0, 3), (4, 7)] {
            web.citation(&json!({"url":"https://example.com","title":"<script>hostile</script>","start_index":start,"end_index":end}), "one two", 0);
        }
        assert_eq!(web.sources.len(), 1);
        assert_eq!(web.citations.len(), 2);
        assert_eq!(web.sources[0].title, "<script>hostile</script>");
        assert!(web.sources[0].cited);
    }

    #[test]
    fn unicode_spans_do_not_slice_bytes_or_guess_ambiguous_prose() {
        assert_eq!(
            normalise_span("**ASCII** [1]", Some(10), Some(13)),
            Some((10, 13))
        );
        assert_eq!(
            normalise_span("café 😀 𐐀 [1]", Some(9), Some(12)),
            Some((9, 12))
        );
        // The same numeric indices refer to different prose after a non-BMP scalar.
        assert!(normalise_span("😀abcdef", Some(3), Some(5)).is_none());
        assert!(normalise_span("a", Some(0), Some(500)).is_none());
        assert!(normalise_span("é", Some(1), Some(2)).is_none());
        assert!(normalise_span("abc", Some(2), Some(1)).is_none());
    }
}
