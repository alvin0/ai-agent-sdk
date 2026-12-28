//! What the callbacks around a tool body read, and what a call makes of their answer. The host
//! links the callbacks themselves.
use super::{
    Fault, ToolOutcome,
    protocol::ToolSettlementOutcome,
    tool_deadline::ToolDeadline,
    wire::{WireFault, decode, encode},
};

/// Write the outcome of a body as the result that a callback gets from its continuation.
pub fn body_result(outcome: &str) -> Result<String, WireFault> {
    public(decode(outcome)?)
}

/// The result of a body that ran out of time.
pub fn late_body_result(deadline: &str) -> Result<String, WireFault> {
    public(decode::<ToolDeadline>(deadline)?.result())
}

/// The history checks the content only when the callbacks are done with it.
fn public(outcome: ToolOutcome) -> Result<String, WireFault> {
    encode(&outcome.project_nested(true).map_err(WireFault::Run)?)
}

impl ToolSettlementOutcome {
    /// Read the answer of the callbacks around a body like the outcome of the body itself. No
    /// history holds the answer of a nested call, so its other fields can have any shape.
    pub(super) fn accept(self, nested: bool) -> Result<Self, Fault> {
        let Self::Returned { result } = self else {
            return Ok(self);
        };
        if !nested {
            return Ok(ToolOutcome {
                admitted: true,
                supplied: Some(Box::new(result.reviewed()?)),
                ..ToolOutcome::default()
            }
            .into());
        }
        let result = result.nested().accept()?;
        Ok(ToolOutcome {
            admitted: true,
            content: Some(result.content),
            error: result.error,
            value: result.value,
            meta: result.meta,
            additional_context: result.additional_context,
            concludes_turn: result.concludes_turn.unwrap_or(false),
            ..ToolOutcome::default()
        }
        .into())
    }
}
