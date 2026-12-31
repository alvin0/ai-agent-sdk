use super::{
    ApprovalRequest, ChildId, HookReply, HookWave, HostValueId, PolicyEffect, PolicyId, PolicyReceipt, Review,
    ToolCall, ToolDeadline, ToolId, ToolPreparation, ToolResult, ToolSettlementOutcome,
};
use crate::run_engine::{
    deep::clarification::{Answer, Request},
    lifecycle_hooks::dispatch::Registry,
    program::work::Answered,
    tool_policy::Callback,
};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub(in crate::run_engine::program) struct Config {
    pub(in crate::run_engine::program) lifecycle: Option<std::sync::Arc<Registry>>,
    pub(in crate::run_engine::program) callbacks: Vec<Callback>,
    pub(in crate::run_engine::program) broker: bool,
    pub(in crate::run_engine::program) checkpoint: bool,
    pub(in crate::run_engine::program) legacy_errors: bool,
    pub(in crate::run_engine::program) awaits_person: bool,
    pub(in crate::run_engine::program) timeout: Option<ToolDeadline>,
    /// The run can ask a person.
    pub(in crate::run_engine::program) asks: Option<super::Asks>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(in crate::run_engine::program) struct Ticket(pub(in crate::run_engine::program) u32);

/// A plain body only needs its identity and the admitted JSON value.
/// Keep the protected raw subtree intact through the outer serialization.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::program) struct PlainCall<'a> {
    pub(super) call_id: &'a str,
    pub(super) tool_name: &'a str,
    pub(super) args: &'a serde_json::value::RawValue,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(in crate::run_engine::program) enum Effect<'a> {
    ExecutePlain {
        tool: ToolId,
        call: PlainCall<'a>,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout: Option<ToolDeadline>,
    },
    Prepare {
        tool: ToolId,
        call: &'a ToolCall,
    },
    Authorize {
        actions: Vec<PolicyEffect>,
        /// The run publishes this request before the host asks its broker.
        #[serde(skip)]
        approval: Option<Box<ApprovalRequest>>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        waits: bool,
    },
    Checkpoint {
        args: HostValueId,
        call: &'a ToolCall,
    },
    Execute {
        #[serde(skip)]
        waits: bool,
        args: HostValueId,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout: Option<ToolDeadline>,
        /// The callbacks around the body.
        #[serde(skip_serializing_if = "<[PolicyId]>::is_empty")]
        around: &'a [PolicyId],
    },
    /// Give a question to the broker.
    Ask {
        request: &'a Request,
        #[serde(skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u32>,
    },
    /// Wait for the answer. The run publishes the question first.
    Answer {
        #[serde(skip)]
        request: &'a Request,
        waits: bool,
    },
    Review {
        args: HostValueId,
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<HookWave>,
        callbacks: &'a [PolicyId],
        result: &'a ToolResult,
    },
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(in crate::run_engine::program) enum Completion {
    Prepared { prepared: ToolPreparation },
    Authorized { replies: Vec<PolicyReceipt> },
    Checkpointed { failure: Option<String> },
    Executed { outcome: ToolSettlementOutcome },
    Asked {},
    Answered { answer: Answer },
    Reviewed { review: Review, hook: Option<HookReply> },
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(in crate::run_engine::program) enum Result {
    Completed {
        result: Box<ToolResult>,
    },
    Fatal(crate::run_engine::thrown::Thrown),
    /// A lifecycle hook stopped the run.
    Stopped {
        message: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::program) struct Step<'a> {
    pub(in crate::run_engine::program) child: ChildId,
    pub(in crate::run_engine::program) ticket: Ticket,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine::program) effect: Option<Effect<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::run_engine::program) done: Option<Result>,
    /// The question that this step answers.
    #[serde(skip)]
    pub(in crate::run_engine::program) answered: Option<Answered>,
}

#[cfg(test)]
mod tests {
    use super::PlainCall;
    use crate::{js_json_utf16, run_engine::wire};

    #[test]
    fn plain_call_embeds_the_protected_argument_once() -> Result<(), Box<dyn std::error::Error>> {
        let args = r#"{"row":[0.000001,null,"a\"b","\ud800","","😀"],"__proto__":true}"#;
        let protected = js_json_utf16::encode(args);
        let call = PlainCall {
            call_id: "parent:1",
            tool_name: "read",
            args: serde_json::from_str(&protected)?,
        };
        let packet = wire::encode(&call)?;
        assert_eq!(
            packet,
            format!(r#"{{"callId":"parent:1","toolName":"read","args":{args}}}"#)
        );
        Ok(())
    }
}
