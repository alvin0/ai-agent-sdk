//! Build a manual operation's terminal record from the model report and clocks.
use super::{Fault, JsonSession, ModelRecord, Stamp, WireFault, encode, operation::Manual};
use crate::run_engine::{
    ModelFailure, Reason,
    observation::record::Ended,
    report::{
        Delivery, DeliveryBoundary, DeliveryMode, OperationCounts, RunReport, Status, UsageReport, usage_diagnostics,
    },
    usage::Usage,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Terminal {
    trace_id: String,
    started: Stamp,
    /// The caller cut off the operation. It may still have finished.
    #[serde(default)]
    aborted: bool,
    caught: Option<Caught>,
    code: Option<String>,
    observation: Option<Observation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Observation {
    mode: DeliveryMode,
    required_boundary: Option<DeliveryBoundary>,
    default_mode: Option<DeliveryMode>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Caught {
    empty: bool,
    /// What an observer may read of the error.
    error: Option<Value>,
}

/// An operation whose report waits for its observer.
pub(super) struct Finished {
    pub(super) id: String,
    pub(super) ended: Stamp,
    pub(super) terminal: Terminal,
    pub(super) calls: Vec<ModelRecord>,
}

#[derive(Serialize)]
struct Outcome {
    report: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<Diagnostic>,
}

#[derive(Serialize)]
struct Diagnostic {
    kind: &'static str,
    #[serde(flatten)]
    detail: super::host::Failure,
}

impl From<ModelFailure> for Diagnostic {
    fn from(error: ModelFailure) -> Self {
        let detail = super::host::Failure::from(error);
        let kind = if detail.code.is_some() {
            "AgentSdkError"
        } else {
            "Error"
        };
        Self { kind, detail }
    }
}

impl JsonSession {
    pub(super) fn manual_terminal(&mut self, finished: Finished) -> Result<String, WireFault> {
        if self.active.is_some() || self.compaction.is_some() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let Some(operation) = self.operation.as_deref_mut() else {
            return finished.outcome(&Manual::default(), None);
        };
        let stamp = finished.ended.clone();
        let actions = operation.finish(finished, &stamp)?;
        self.answer_operation(&actions, &[])
    }
}

impl Finished {
    pub(super) fn completed(&self) -> bool {
        self.terminal.caught.is_none()
    }

    /// How the compaction itself ended. An abort may come after it.
    pub(super) fn observed(&self) -> Ended {
        match &self.terminal.caught {
            None => Status::Success.into(),
            Some(caught) => Ended {
                status: self.terminal.failed(),
                error: caught.error.clone(),
            },
        }
    }

    /// Every call of the operation shares its delivery.
    pub(super) fn deliver(&mut self, delivery: &Delivery) {
        for call in &mut self.calls {
            call.delivery.clone_from(delivery);
        }
    }

    pub(super) fn outcome(&self, operation: &Manual, observed: Option<Delivery>) -> Result<String, WireFault> {
        encode(&Outcome {
            report: self.report(operation, observed)?,
            failure: self.terminal.failure().map(Diagnostic::from),
        })
    }

    pub(super) fn report(&self, operation: &Manual, observed: Option<Delivery>) -> Result<Value, WireFault> {
        let Self {
            id,
            ended,
            terminal,
            calls,
        } = self;
        let mut usage = Usage::default();
        for report in calls {
            usage.record(Some(&report.reported), report.authoritative);
        }
        let evidence = usage.finish();
        let usage = UsageReport::new(&evidence, calls);
        // A failed compaction fails its run too, with the same code.
        let code = Some(terminal.code.as_deref().unwrap_or("OPERATION_FAILED"));
        let rows = match (terminal.caught.is_some(), terminal.aborted) {
            (true, _) => &[code, code][..],
            (false, true) => &[code][..],
            (false, false) => &[],
        };
        let errors = usage_diagnostics((calls, operation.ledger.failures()), &usage, &Reason::Completed, rows);
        let hooks = operation.hooks.clone();
        let counts = match operation.refused {
            Some(status) => OperationCounts::unprepared(hooks, status),
            None => OperationCounts::before_turn(hooks, true).maintenance(calls, self.observed().status),
        };
        serde_json::to_value(RunReport {
            kind: "run-terminal-record",
            run_id: id,
            trace_id: &terminal.trace_id,
            started_at: &terminal.started.at,
            ended_at: &ended.at,
            duration_ms: (ended.monotonic_ms - terminal.started.monotonic_ms).max(0.0),
            status: terminal.status(),
            usage,
            model_calls: calls,
            tool_source_snapshots: &[],
            operation_counts: counts,
            errors,
            delivery: terminal.delivery(observed)?,
        })
        .map_err(WireFault::Output)
    }
}

impl Terminal {
    fn failed(&self) -> Status {
        if self.aborted { Status::Aborted } else { Status::Error }
    }

    pub(super) fn status(&self) -> Status {
        if self.aborted || self.caught.is_some() {
            self.failed()
        } else {
            Status::Success
        }
    }

    /// The error in place of a thrown nothing.
    fn failure(&self) -> Option<ModelFailure> {
        let caught = self.caught.as_ref()?;
        caught.empty.then(|| ModelFailure::summary_failure("Compaction failed"))
    }

    fn delivery(&self, observed: Option<Delivery>) -> Result<Delivery, WireFault> {
        let mut delivery = observed.unwrap_or_else(Delivery::disabled);
        if let Some(policy) = &self.observation {
            // A getter may change mode between admission and publication.
            // Derive the requested boundary from the admission-time sample.
            let boundary = match (policy.required_boundary, policy.default_mode) {
                (Some(boundary), None) => boundary,
                (None, Some(DeliveryMode::Operational)) => DeliveryBoundary::None,
                (None, Some(DeliveryMode::Audit | DeliveryMode::Reliable)) => DeliveryBoundary::LocalDurable,
                _ => return Err(WireFault::Run(Fault::InvalidConfig)),
            };
            if (policy.mode == DeliveryMode::Operational) != (boundary == DeliveryBoundary::None) {
                return Err(WireFault::Run(Fault::InvalidConfig));
            }
            delivery = delivery.with_requirement(boundary);
        }
        Ok(delivery)
    }
}
