//! Build a manual operation's terminal record from the model report and clocks.
use super::{Fault, JsonSession, ModelRecord, Stamp, WireFault, encode};
use crate::run_engine::{
    ModelFailure, Reason,
    report::{
        Delivery, DeliveryBoundary, DeliveryMode, OperationCounts, RunReport, Status, UsageReport, usage_diagnostics,
    },
    usage::Usage,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Terminal {
    trace_id: String,
    started: Stamp,
    status: Option<Status>,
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
    aborted: bool,
    empty: bool,
}

#[derive(Serialize)]
struct Outcome<'a> {
    report: &'a serde_json::value::RawValue,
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

impl Terminal {
    fn classification(&self) -> Result<(Status, Option<ModelFailure>), WireFault> {
        match (self.status, self.caught.as_ref()) {
            (status, None) => Ok((status.unwrap_or(Status::Success), None)),
            (None, Some(error)) if error.aborted => Ok((
                Status::Aborted,
                Some(ModelFailure::local(
                    "RUNTIME_OPERATION_ABORTED",
                    "Runtime operation was aborted".into(),
                )),
            )),
            (None, Some(error)) => Ok((
                Status::Error,
                error.empty.then(|| ModelFailure::summary_failure("Compaction failed")),
            )),
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }
}

impl JsonSession {
    pub(super) fn manual_terminal(
        &self,
        (run_id, ended): (&str, &Stamp),
        terminal: &Terminal,
        calls: &[ModelRecord],
    ) -> Result<String, WireFault> {
        let (status, failure) = terminal.classification()?;
        let code = if matches!(status, Status::Aborted) && terminal.caught.is_some() {
            Some("RUNTIME_OPERATION_ABORTED")
        } else {
            terminal.code.as_deref()
        };
        if self.active.is_some()
            || self.compaction.is_some()
            || !matches!(status, Status::Success | Status::Error | Status::Aborted)
        {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let mut usage = Usage::default();
        for report in calls {
            usage.record(Some(&report.reported), report.authoritative);
        }
        let evidence = usage.finish();
        let usage = UsageReport::new(&evidence, calls);
        let counts = OperationCounts::maintenance(calls, status);
        let (reason, abort) = match status {
            Status::Success => (Reason::Completed, None),
            Status::Aborted => (Reason::Aborted, code),
            Status::Error => (
                Reason::Error {
                    failure: ModelFailure::local(code.unwrap_or("COMPACTION_FAILED"), "Agent operation failed".into()),
                },
                None,
            ),
            Status::Rejected | Status::Unknown => return Err(WireFault::Run(Fault::CompletionKind)),
        };
        let errors = terminal_errors(calls, &usage, &reason, (code, abort));
        let delivery = terminal.delivery(calls)?;
        let report = RunReport {
            kind: "run-terminal-record",
            run_id,
            trace_id: &terminal.trace_id,
            started_at: &terminal.started.at,
            ended_at: &ended.at,
            duration_ms: (ended.monotonic_ms - terminal.started.monotonic_ms).max(0.0),
            status,
            usage,
            model_calls: calls,
            tool_source_snapshots: &[],
            operation_counts: counts,
            errors,
            delivery,
        };
        if terminal.status.is_some() {
            return encode(&report);
        }
        let raw = serde_json::value::to_raw_value(&report).map_err(WireFault::Output)?;
        encode(&Outcome {
            report: &raw,
            failure: failure.map(Diagnostic::from),
        })
    }
}

impl Terminal {
    fn delivery(&self, calls: &[ModelRecord]) -> Result<Delivery, WireFault> {
        let mut delivery = self
            .observation
            .as_ref()
            .map_or_else(Delivery::disabled, |policy| Delivery::observed(policy.mode));
        for call in calls {
            delivery.absorb(&call.delivery);
        }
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

fn terminal_errors(
    calls: &[ModelRecord],
    usage: &UsageReport<'_>,
    reason: &Reason,
    (code, abort): (Option<&str>, Option<&str>),
) -> serde_json::Value {
    let mut errors = usage_diagnostics(calls, usage, reason, abort);
    if let Some(code) = code
        && let Some(rows) = errors.as_array_mut()
        && let Some(index) = rows
            .iter()
            .rposition(|row| row.get("code").and_then(serde_json::Value::as_str) == Some(code))
        && let Some(tail) = rows.get_mut(index..)
    {
        // The public manual-operation error uses the last recorded diagnostic.
        tail.rotate_left(1);
    }
    errors
}
