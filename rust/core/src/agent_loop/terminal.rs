use super::effects::Effects;
use crate::{
    agent_mode::control_names::UNCHANGED_ANSWER_MARKER as MARKER,
    io::{
        AbortSignal, Host,
        bridge::policy::{Effect, Fault},
    },
    js_json_utf16,
    provider_http::policy::js_trim,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;

const FOOTER: &str = concat!(
    "The remaining work is unverified. Completed tool results remain in the conversation",
    " history for continuation; they must not be repeated just because this run ended."
);

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn public_text(value: &str) -> String {
    let mut value = value.replace(MARKER, "");
    if let Some(start) = value.rfind("<<")
        && value.get(start..).is_some_and(|tail| MARKER.starts_with(js_trim(tail)))
    {
        value.truncate(start);
    }
    value
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Evidence {
    pub(crate) tool_name: String,
    pub(crate) text: String,
}

impl Evidence {
    pub(crate) fn excerpt(tool_name: &str, content: &str) -> Option<Self> {
        let content = public_text(content);
        if js_trim(&content).is_empty() {
            return None;
        }
        let mut text = js_json_utf16::truncate(&content, 2_000);
        if text != content {
            text.push_str("\n[Excerpt; full output remains in history.]");
        }
        Some(Self {
            tool_name: tool_name.into(),
            text,
        })
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// Provider-free recovery for a terminal step. It does not mark a task as complete.
pub struct Recovery {
    pub(crate) text: String,
    pub(crate) default_text: String,
    pub(crate) evidence: Vec<Evidence>,
}

pub(crate) fn label(kind: &str, budget: Option<&str>) -> String {
    match kind {
        "budget-exhausted" => format!("{} budget exhausted", budget.unwrap_or_default()),
        "max-tokens" => "model output limit reached".into(),
        "usage-unavailable" => "usage accounting unavailable".into(),
        _ => "execution could not finish".into(),
    }
}

impl Recovery {
    /// Partial answer after removing control markers. Empty if the run yielded no text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Default text if formatting is omitted, fails or returns blank text.
    pub fn default_text(&self) -> &str {
        &self.default_text
    }

    /// Up to eight public excerpts, in conversation order.
    pub fn evidence(&self) -> impl ExactSizeIterator<Item = (&str, &str)> {
        self.evidence
            .iter()
            .map(|item| (item.tool_name.as_str(), item.text.as_str()))
    }

    pub(crate) fn new(label: &str, previous: &str, mut evidence: Vec<Evidence>) -> Self {
        let text = public_text(previous);
        if evidence.len() > 8 {
            evidence.drain(..evidence.len() - 8);
        }
        let mut output = format!("The request is not fully completed: {label}.");
        if !js_trim(&text).is_empty() {
            output.push_str("\n\nSaved answer so far:\n\n");
            output.push_str(&js_json_utf16::truncate(&text, 12_000));
        }
        if !evidence.is_empty() {
            output.push_str("\n\nRecorded tool results:");
            for result in &evidence {
                output.push_str("\n\n- ");
                output.push_str(&result.tool_name);
                output.push_str(": ");
                output.push_str(&result.text);
            }
        }
        let mut default_text = js_json_utf16::truncate(&output, 24_000 - FOOTER.len() - 2);
        default_text.push_str("\n\n");
        default_text.push_str(FOOTER);
        Self {
            text,
            default_text,
            evidence,
        }
    }

    pub(crate) fn finish(self, formatted: Option<&str>) -> String {
        let formatted = formatted.map(public_text).filter(|text| !js_trim(text).is_empty());
        formatted.map_or(self.default_text, |text| js_json_utf16::truncate(&text, 24_000))
    }
}

fn recorded_results(fx: &mut Effect<'_>) -> Result<Vec<Evidence>, Fault> {
    let entries = fx("entries", Value::Null)?;
    let entries = entries.as_array().map(Vec::as_slice).unwrap_or_default();
    let boundary = entries
        .iter()
        .rfind(|entry| entry.get(1).is_some_and(|kind| kind == "human"))
        .and_then(|entry| entry.get(0))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let mut names = HashMap::new();
    let mut results = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        if entry.get(0).and_then(Value::as_u64).unwrap_or_default() <= boundary {
            continue;
        }
        match entry.get(1).and_then(Value::as_str) {
            Some("tool-call") => {
                if let Some((id, name)) = entry
                    .get(2)
                    .and_then(Value::as_str)
                    .zip(entry.get(3).and_then(Value::as_str))
                {
                    names.insert(id, name);
                }
            }
            Some("tool-result") => {
                let Some(name) = entry
                    .get(2)
                    .and_then(Value::as_str)
                    .and_then(|id| names.get(id))
                    .copied()
                else {
                    continue;
                };
                if fx("exempt", json!(name))? == true {
                    continue;
                }
                let content = fx("result", json!(index))?;
                results.extend(Evidence::excerpt(name, text(&content)));
            }
            _ => {}
        }
    }
    Ok(results)
}

pub fn recovery(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let previous = fx("text", Value::Null)?;
    let evidence = recorded_results(fx)?;
    let label = label(input.get("kind").map_or("", text), input.get("budget").map(text));
    let recovery = Recovery::new(&label, text(&previous), evidence);
    let formatted = fx("format", json!(&recovery)).ok();
    Ok(json!(recovery.finish(formatted.as_ref().and_then(Value::as_str))))
}

async fn already_answered<H: Host>(fx: &Effects<'_, H>) -> Result<bool, Value> {
    if js_trim(text(&fx.get("text").await?)).is_empty() && !fx.flag("image").await? {
        return Ok(false);
    }
    let reason = fx.get("reason").await?;
    Ok(match reason.get("kind").and_then(Value::as_str) {
        Some("completed" | "concluded-by-tool") => true,
        Some("budget-exhausted") => reason.get("forcedFinalAnswer") == Some(&Value::Bool(true)),
        _ => false,
    })
}

async fn at_step_limit<H: Host>(fx: &Effects<'_, H>) -> Result<bool, Value> {
    let limits = fx.get("steps").await?;
    Ok(limits.get(0).and_then(Value::as_f64).unwrap_or_default()
        >= limits.get(1).and_then(Value::as_f64).unwrap_or(f64::INFINITY))
}

async fn should_recover<H: Host>(fx: &Effects<'_, H>) -> Result<bool, Value> {
    if !fx.flag("enabled").await?
        || fx.flag("aborted").await?
        || fx
            .get("reason")
            .await?
            .get("kind")
            .is_some_and(|kind| kind == "aborted")
    {
        return Ok(false);
    }
    if !already_answered(fx).await? {
        return Ok(true);
    }
    if !fx.flag("unanswered").await? {
        return Ok(false);
    }
    let completed = fx
        .get("reason")
        .await?
        .get("kind")
        .is_some_and(|kind| kind == "completed");
    Ok(!completed || at_step_limit(fx).await? || fx.flag("admittedStop").await?)
}

pub async fn run(host: &impl Host) -> Result<Value, Value> {
    let fx = Effects {
        host,
        signal: AbortSignal::default(),
    };
    if !should_recover(&fx).await? {
        return Ok(Value::Null);
    }
    fx.get("deliver").await?;
    if already_answered(&fx).await? && !fx.flag("setAdmission").await? {
        let reason = if at_step_limit(&fx).await? {
            json!({ "kind": "budget-exhausted", "budget": "steps", "forcedFinalAnswer": false })
        } else {
            json!({
                "kind": "error",
                "failure": { "code": "UNANSWERED_INPUT", "message": "Accepted input remains unanswered." }
            })
        };
        fx.call("setReason", reason).await?;
    }
    if fx
        .get("reason")
        .await?
        .get("kind")
        .is_some_and(|kind| kind == "completed")
    {
        fx.call(
            "setReason",
            json!({ "kind": "error",
            "failure": { "code": "EMPTY_FINAL_ANSWER", "message": "The model ended without an answer." } }),
        )
        .await?;
    }
    fx.get("publish").await
}
