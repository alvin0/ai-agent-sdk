//! Public observation data derived once from the owned run.
use super::sequence::Cursor;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Runtime {
    Browser,
    Edge,
    Node,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Resource {
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sdk_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime: Option<Runtime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    service_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attributes: Option<Map<String, Value>>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(in crate::run_engine) enum Name {
    #[serde(rename = "sdk.agent.run")]
    Run,
    #[serde(rename = "sdk.agent.turn")]
    Turn,
    #[serde(rename = "sdk.tool.call")]
    Tool,
    #[serde(rename = "sdk.hook.call")]
    Hook,
    #[serde(rename = "sdk.skill.operation")]
    Skill,
    #[serde(rename = "sdk.user.input.wait")]
    UserInput,
    #[serde(rename = "sdk.memory.operation")]
    Memory,
    #[serde(rename = "sdk.compaction")]
    Compaction,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) enum Phase {
    Start,
    End,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Correlation {
    pub(super) trace_id: String,
    pub(super) span_id: String,
    pub(super) parent_span_id: Option<String>,
    pub(super) run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) conversation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) turn_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) model_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) attempt_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) provider_request_id: Option<String>,
}

impl Correlation {
    pub(in crate::run_engine) fn trace_id(&self) -> &str {
        &self.trace_id
    }

    pub(super) fn span_id(&self) -> &str {
        &self.span_id
    }

    pub(super) fn validate(&self, run_id: &str, traceparent: &str) -> bool {
        self.run_id == run_id
            && valid_id(&self.trace_id, 32)
            && valid_id(&self.span_id, 16)
            && self.parent_span_id.as_ref().is_none_or(|parent| valid_id(parent, 16))
            && [
                &self.conversation_id,
                &self.session_id,
                &self.turn_id,
                &self.tool_call_id,
                &self.model_call_id,
                &self.attempt_id,
                &self.provider_request_id,
            ]
            .into_iter()
            .flatten()
            .all(|id| !id.is_empty())
            && traceparent
                .strip_prefix("00-")
                .and_then(|rest| rest.strip_prefix(&self.trace_id))
                .and_then(|rest| rest.strip_prefix('-'))
                .and_then(|rest| rest.strip_prefix(&self.span_id))
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(|flags| flags.len() == 2 && flags.bytes().all(lower_hex))
    }
}

fn valid_id(id: &str, len: usize) -> bool {
    id.len() == len && id.bytes().all(lower_hex) && id.bytes().any(|digit| digit != b'0')
}

fn lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Priority {
    Critical,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Event {
    schema_version: u8,
    pub(in crate::run_engine) event_id: String,
    sequence: Cursor,
    name: Name,
    phase: Phase,
    occurred_at: String,
    monotonic_ms: f64,
    priority: Priority,
    #[serde(serialize_with = "resource")]
    resource: Arc<Resource>,
    correlation: Correlation,
    data: Map<String, Value>,
}

fn resource<S: serde::Serializer>(value: &Arc<Resource>, serializer: S) -> Result<S::Ok, S::Error> {
    value.as_ref().serialize(serializer)
}

impl Event {
    pub(super) fn critical(
        (event_id, sequence): (String, Cursor),
        (name, phase): (Name, Phase),
        (occurred_at, monotonic_ms): (String, f64),
        (resource, correlation, data): (Arc<Resource>, Correlation, Map<String, Value>),
    ) -> Self {
        Self {
            schema_version: 1,
            event_id,
            sequence,
            name,
            phase,
            occurred_at,
            monotonic_ms,
            priority: Priority::Critical,
            resource,
            correlation,
            data,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(in crate::run_engine) struct SpanHandle(pub(super) u32);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Open {
    pub(super) name: Name,
    pub(super) run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) parent: Option<Correlation>,
    pub(super) correlation: Map<String, Value>,
    pub(super) started_at: String,
    pub(super) monotonic_ms: f64,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum Action {
    Open {
        handle: SpanHandle,
        input: Box<Open>,
    },
    End {
        handle: SpanHandle,
        status: crate::run_engine::report::Status,
        ended_at: String,
        monotonic_ms: f64,
    },
    #[serde(rename = "capture")]
    Retained {
        event: Value,
        checkpoint: bool,
    },
    Capture {
        event: Box<Event>,
        checkpoint: bool,
    },
}
