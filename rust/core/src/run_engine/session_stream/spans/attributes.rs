//! Spans are serialized once with their batch. Only a nested tool frame
//! can borrow the identifiers directly: chat and root outlive the mutable
//! borrow of the span store while the rest of the batch is assembled.
use super::{Kind, Serialize, Value};
use serde_json::Map;

#[derive(Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session_stream) enum Attributes<'a> {
    Root {
        #[serde(rename = "gen_ai.operation.name")]
        operation: Kind,
        #[serde(rename = "gen_ai.agent.id")]
        agent: String,
        #[serde(rename = "gen_ai.agent.name")]
        name: String,
        #[serde(rename = "gen_ai.request.model")]
        model: String,
        #[serde(rename = "gen_ai.conversation.id", skip_serializing_if = "Option::is_none")]
        conversation: Option<String>,
    },
    Chat {
        #[serde(rename = "gen_ai.operation.name")]
        operation: Kind,
        #[serde(rename = "gen_ai.request.model")]
        model: String,
        turn: u32,
        step: u32,
        #[serde(rename = "forcedFinal")]
        forced_final: bool,
        #[serde(rename = "gen_ai.request.reasoning_effort", skip_serializing_if = "Option::is_none")]
        reasoning: Option<String>,
        phase: &'static str,
    },
    Program {
        #[serde(rename = "gen_ai.operation.name")]
        operation: Kind,
        #[serde(rename = "gen_ai.tool.name")]
        name: &'a str,
        #[serde(rename = "gen_ai.tool.call.id")]
        call: &'a str,
        #[serde(rename = "sdk.tool.parent_call_id")]
        parent: &'a str,
    },
    Maintenance(Map<String, Value>),
}
