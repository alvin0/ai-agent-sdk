//! The decision belongs to one body. Result interceptors observe that
//! decision on a successful local result and can still replace the result.
use super::{ToolDeadline, ToolMetadata, ToolResult};
use crate::run_engine::{Completion, ToolSettlement, agent::ToolContext, protocol::ToolSettlementOutcome};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// Completion of one authorized local call. Each call starts without a
/// conclusion request, even if another tool uses the same name.
#[derive(Clone)]
pub struct ToolCompletion {
    requested: Arc<AtomicBool>,
    metadata: Option<ToolMetadata>,
}

impl ToolContext {
    /// End this turn if the tool succeeds. Idempotent. A call from a program
    /// can conclude the turn even when the program subsequently fails.
    pub fn conclude_turn(&self) {
        self.conclusion.store(true, Ordering::Release);
    }

    /// Capture the call's completion state before giving its context to the body.
    /// No application metadata is added when the callback is absent.
    pub fn completion(&self, metadata: Option<ToolMetadata>) -> ToolCompletion {
        ToolCompletion {
            requested: self.conclusion.clone(),
            metadata,
        }
    }
}

impl ToolCompletion {
    /// Complete a local result before giving it back to the execution chain.
    pub fn rendered(&self, result: &mut ToolResult) {
        if !result.is_error() && self.requested.load(Ordering::Acquire) {
            result.concludes_turn = Some(true);
        }
        if let Some(meta) = &self.metadata {
            meta.rendered(result);
        }
    }

    /// Let the metadata callback see only a failure that survived all wrappers.
    pub fn reviewed(&self, result: &mut ToolResult) {
        if let Some(meta) = &self.metadata {
            meta.reviewed(result);
        }
    }

    /// Attach body effects to a direct call. Final rendering discards a
    /// conclusion request if the result fails validation.
    pub fn completed(&self, reply: &mut Completion) {
        if let Completion::Tool { result, .. } = reply {
            result.concludes_turn |= self.requested.load(Ordering::Acquire);
        }
        if let Some(meta) = &self.metadata {
            meta.completed(reply);
        }
    }

    /// Attach effects to a successful local receipt, excluding expired slots.
    pub fn settled(&self, reply: &mut ToolSettlement, deadline: Option<ToolDeadline>) {
        if let ToolSettlementOutcome::Result { result } = &mut reply.outcome {
            result.concludes_turn |= self.requested.load(Ordering::Acquire);
        }
        if let Some(meta) = &self.metadata {
            meta.settled(reply, deadline);
        }
    }
}
