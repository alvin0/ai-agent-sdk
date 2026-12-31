//! Keep oversized results in the Rust run while the store saves the text.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub(in crate::run_engine) text: String,
    pub(in crate::run_engine) call_id: String,
    pub(in crate::run_engine) tool_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Record {
    locator: Option<String>,
    bytes: Option<serde_json::Number>,
    retrieval: Option<String>,
    notice_bytes: Option<String>,
}

pub(in crate::run_engine) struct Overflow {
    pub(in crate::run_engine) maximum: u64,
    pub(in crate::run_engine) estimated: u64,
    pub(in crate::run_engine) text: String,
}

impl Overflow {
    pub(in crate::run_engine) fn render(self, record: Option<Record>) -> (String, &'static str, Value) {
        let Self {
            maximum,
            estimated,
            text,
        } = self;
        let maximum_as_float = serde_json::Number::from(maximum).as_f64().unwrap_or_default();
        let budget = maximum.to_string();
        if let Some(Record {
            locator: Some(locator),
            bytes: Some(bytes),
            retrieval: Some(retrieval),
            notice_bytes,
        }) = record
            && let Some(amount) = bytes.as_f64()
        {
            let preview_budget = crate::tool::result::preview_budget(maximum_as_float);
            let (text, _) = crate::agent_loop::output::shorten_to(&text, preview_budget);
            let notice = crate::tool::result::overflow_notice(&json!({
                "budget": budget,
                "bytes": notice_bytes.unwrap_or_else(|| ryu_js::Buffer::new().format(amount).to_owned()),
                "retrieval": retrieval,
            }));
            return (
                text + notice.as_str().unwrap_or_default(),
                "outputSpilled",
                json!({"locator": locator, "bytes": bytes, "estimatedTokens": estimated}),
            );
        }
        let (text, original) = crate::agent_loop::output::shorten_to(&text, maximum_as_float);
        let notice =
            crate::tool::result::overflow_notice(&json!({ "budget": budget, "original": original.to_string() }));
        (
            text + notice.as_str().unwrap_or_default(),
            "outputTruncated",
            json!({
                "estimatedTokens": original, "budget": maximum,
            }),
        )
    }
}

use crate::{
    run_engine::{Completion, Effect, EffectId, agent::Error},
    tool_output::spill::{SpillContext, SpillRecord},
};

impl Effect {
    /// Take the retained output and identity for the store, without converting them to JSON.
    pub fn spill_call(self) -> Result<(EffectId, String, SpillContext), Error> {
        let Self::SpillToolOutput { id, request } = self else {
            return Err(Error::host("not a spill effect"));
        };
        let Request {
            text,
            tool_name,
            call_id,
        } = *request;
        Ok((id, text, SpillContext { tool_name, call_id }))
    }
}

impl Completion {
    /// A rejected save uses the same truncation fallback as a session without storage.
    pub fn spilled(id: EffectId, result: Result<SpillRecord, Error>) -> Self {
        let record = result.ok().map(|saved| Record {
            locator: Some(saved.locator),
            bytes: Some(saved.bytes.into()),
            retrieval: Some(saved.retrieval),
            notice_bytes: Some(saved.bytes.to_string()),
        });
        Self::ToolOutputSpilled { id, record }
    }
}
