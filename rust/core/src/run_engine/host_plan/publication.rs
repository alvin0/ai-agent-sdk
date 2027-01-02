//! Ordering of the synchronous publication prelude, deferred work and accounting.
use crate::run_engine::{Completion, ModelFailure};

/// Host responsibilities before any observation or estimate is delivered.
pub enum Prelude {
    /// Stop expired tool timers.
    Retire,
    /// Project a changed program catalog.
    Catalog,
    /// Bind correlation to the logger.
    Correlate,
    /// Report nonfatal hook failures.
    Warn,
    /// Stop here if the run was refused.
    Admit,
    /// Release observer handles.
    Forget,
}

/// Run the pending prelude in order. A thrown host exception interrupts the packet.
pub fn prepare<E>(mut apply: impl FnMut(Prelude) -> Result<(), E>) -> Result<(), E> {
    apply(Prelude::Retire)?;
    apply(Prelude::Catalog)?;
    apply(Prelude::Correlate)?;
    apply(Prelude::Warn)?;
    apply(Prelude::Admit)?;
    apply(Prelude::Forget)
}

/// First action after the synchronous prelude.
pub enum Delivery {
    /// Wait for observations.
    Observe,
    /// Obtain a usage estimate.
    Estimate,
    /// Start the provider scope, if any, and resume.
    Proceed,
}

/// Inspect estimation only when there is no pending observation.
pub fn delivery<E>(observations: bool, estimate: impl FnOnce() -> Result<bool, E>) -> Result<Delivery, E> {
    if observations {
        Ok(Delivery::Observe)
    } else if estimate()? {
        Ok(Delivery::Estimate)
    } else {
        Ok(Delivery::Proceed)
    }
}

/// Admission error to publish. Retained caller errors take precedence.
#[derive(PartialEq, Eq)]
pub enum Refusal {
    /// Caller-provided exception.
    Retained,
    /// Aborted signal.
    Aborted,
    /// Stop requested by a lifecycle handler.
    Stopped,
    /// A lifecycle handler denied a model switch.
    Switch,
    /// Another admission fault.
    Other,
}

impl Refusal {
    /// Determine the kind before constructing the binding's error object.
    pub fn classify<E>(
        retained: bool,
        aborted: impl FnOnce() -> Result<bool, E>,
        code: Option<&str>,
    ) -> Result<Self, E> {
        Ok(if retained {
            Self::Retained
        } else if aborted()? {
            Self::Aborted
        } else {
            match code {
                Some(ModelFailure::HOOK_STOP) => Self::Stopped,
                Some(ModelFailure::SWITCH_DENIED) => Self::Switch,
                _ => Self::Other,
            }
        })
    }
}

#[derive(PartialEq, Eq)]
enum Scope {
    Retain,
    Sequence,
    Model,
}

enum Receipt {
    Other,
    Closed,
    Read(bool),
    Maintenance,
    Failure,
}

impl Scope {
    fn advance(self, next: Receipt) -> Self {
        match (self, next) {
            (Self::Model, _) | (_, Receipt::Closed | Receipt::Read(true)) => Self::Model,
            (Self::Sequence, _) | (_, Receipt::Maintenance | Receipt::Failure) => Self::Sequence,
            _ => Self::Retain,
        }
    }
}

/// Classify the entire batch of completion tags. Model settlement wins over a sequence drain.
pub fn classify(tags: &str) -> &'static str {
    let mut scope = Scope::Retain;
    for tag in tags.split(',') {
        scope = scope.advance(match tag {
            "modelClosed" => Receipt::Closed,
            "model:true" => Receipt::Read(true),
            "maintenanceComplete" => Receipt::Maintenance,
            "failure" => Receipt::Failure,
            _ => Receipt::Other,
        });
        if scope == Scope::Model {
            return "model";
        }
    }
    if scope == Scope::Sequence { "sequence" } else { "retain" }
}

pub(in crate::run_engine) fn final_read(replies: &[Completion]) -> bool {
    let item = match replies {
        [Completion::ModelClosed { .. }] => Receipt::Closed,
        [Completion::Model { eof, chunks, .. }] => Receipt::Read(
            *eof && matches!(
                chunks.as_slice(),
                [] | [crate::model::StreamChunk::Known(
                    crate::model::KnownStreamChunk::Finish { .. }
                )]
            ),
        ),
        _ => Receipt::Other,
    };
    Scope::Retain.advance(item) == Scope::Model
}

#[cfg(test)]
mod tests {
    use super::classify;

    #[test]
    fn whole_batch_preserves_lease_priority() {
        assert_eq!(classify(""), "retain");
        assert_eq!(classify("toolStarted,model:false"), "retain");
        assert_eq!(classify("failure,model:false"), "sequence");
        assert_eq!(classify("maintenanceComplete,model:true,failure"), "model");
        assert_eq!(classify("modelClosed,maintenanceComplete"), "model");
    }
}
