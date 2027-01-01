//! Bind exactly the execution slots selected at launch, after all argument edits and authorization.
use super::{Error, LocalTool, ToolResult, ToolReview};
use crate::run_engine::{
    SlotId, ToolOutcome, ToolSettlement, WireFault,
    agent::PreparedTool,
    authorization::PolicyId,
    protocol::{ToolFailure, ToolSettlementOutcome},
    thrown::Thrown,
    tool_deadline::ToolDeadline,
    tool_result::rendering::settlement,
};
use serde_json::Value;

/// Execution policy slots are delivered outermost first. The host supplies their registered backends.
pub fn execution_chain(
    policies: Vec<PolicyId>,
    call: &ToolReview,
    mut wrap: impl FnMut(usize, ToolReview, LocalTool) -> Result<LocalTool, Error>,
    mut body: LocalTool,
) -> Result<LocalTool, Error> {
    for id in policies.into_iter().rev() {
        let index = id
            .interceptor_index()?
            .ok_or_else(|| Error::host("missing execution policy"))?;
        body = wrap(index, call.clone(), body)?;
    }
    Ok(body)
}

impl PreparedTool {
    /// Render a local body result before returning it to a backend or operation store.
    pub fn local_outcome(value: Result<Value, Error>) -> Result<ToolResult, Error> {
        if let Err(error @ Error::FatalTool { .. }) = value {
            return Err(error);
        }
        crate::run_engine::agent::local_outcome(value)
            .project_nested(true)
            .map_err(WireFault::Run)
            .map_err(Error::from)
    }
}

impl ToolDeadline {
    /// The local deadline produces a result visible to the execution backend, including the store.
    pub fn elapsed_result(self) -> Result<ToolResult, Error> {
        self.result()
            .project_nested(true)
            .map_err(WireFault::Run)
            .map_err(Error::from)
    }
}

impl ToolSettlement {
    /// Return a committed or recovered operation for ordinary result review.
    /// Errors thrown by the adapter skip post-policy. Fatal policy rejections also stop the turn.
    pub fn executed(slot: SlotId, reply: Result<ToolResult, Error>) -> Self {
        let outcome = match reply {
            Ok(result) => ToolOutcome {
                admitted: true,
                supplied: Some(Box::new(result)),
                ..ToolOutcome::default()
            }
            .into(),
            Err(error) => ToolSettlementOutcome::Fault(execution_fault(error)),
        };
        Self { slot, outcome }
    }
}

fn execution_fault(error: Error) -> Thrown {
    let (failure, fatal) = match error {
        Error::FatalTool { code, message } => return Thrown::fatal_tool(code, message),
        Error::Tool { code, message } => (
            ToolFailure {
                code,
                message,
                extra: None,
            },
            true,
        ),
        other => (
            ToolFailure {
                code: "TOOL_FAILED".into(),
                message: other.to_string(),
                extra: None,
            },
            false,
        ),
    };
    Thrown::execution(failure, fatal)
}

impl ToolSettlement {
    /// Expiry of the timer enclosing authorization, the body and result review.
    pub fn pipeline_timeout(slot: SlotId) -> Self {
        Self {
            slot,
            outcome: ToolSettlementOutcome::PipelineTimedOut,
        }
    }

    /// A scheduled call returned or its timer fired.
    pub fn settled(slot: SlotId, result: Option<Result<Value, Error>>) -> Self {
        let outcome = result.map_or(
            ToolSettlementOutcome::TimedOut {
                meta: None,
                unshared: None,
            },
            settlement,
        );
        Self { slot, outcome }
    }
}
