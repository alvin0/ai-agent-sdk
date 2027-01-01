//! Receipt construction for the immediate execution path and settled batches.
use super::{Error, ToolMode, ToolOutcome, Value, failure};
use crate::run_engine::{
    Completion, EffectId, SlotId, ToolPreparation, ToolSettlement, protocol::ToolSettlementOutcome,
    tool_result::rendering::body_outcome,
};

impl Completion {
    /// Receipt for a prepared or invalid call.
    pub fn prepared(id: EffectId, slot: SlotId, result: Result<ToolMode, Error>) -> Self {
        let preparation = match result {
            Ok(mode) => ToolPreparation::Ready {
                args: slot.into(),
                mode,
            },
            Err(error) => ToolPreparation::Failed { error: failure(error) },
        };
        Self::ToolPrepared { id, preparation }
    }

    /// Receipt for a direct exclusive call.
    pub fn executed(id: EffectId, result: Result<Value, Error>) -> Self {
        Self::Tool {
            id,
            result: Box::new(body_outcome(result)),
        }
    }
}

impl ToolOutcome {
    /// Whether the native tool body produced a successful result.
    pub(crate) fn observed_success(&self) -> bool {
        self.error.is_none() && !self.supplied.as_ref().is_some_and(|result| result.is_error())
    }
}

impl ToolSettlement {
    /// Identity and success of a native tool body without its return value.
    pub(crate) fn observed(&self) -> (SlotId, bool) {
        let ok = matches!(&self.outcome,ToolSettlementOutcome::Result {result} if result.observed_success());
        (self.slot, ok)
    }
}
