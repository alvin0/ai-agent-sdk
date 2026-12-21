//! A lifecycle stop can precede turn admission. Preserve its original
//! run identity and clocks without opening an artificial model turn.
use super::{AdmissionFault, Fault, Host, JsonSession, Start, WireFault, publication};
use crate::run_engine::{
    report::{Delivery, OperationCounts, RunReport, Status, UsageReport},
    session::Stamp,
    usage::Usage,
};
use serde_json::json;

pub(super) struct AdmissionClock {
    run_id: String,
    trace_id: String,
    start: Stamp,
    pub(super) end: Stamp,
}

impl AdmissionClock {
    pub(super) fn open(input: &Start) -> Self {
        Self {
            run_id: input.run_id.clone(),
            trace_id: input.report_trace_id.as_ref().unwrap_or(&input.trace_id).clone(),
            start: input.stamp.clone(),
            end: input.stamp.clone(),
        }
    }

    fn rejection(&self, code: &'static str) -> Result<serde_json::Value, WireFault> {
        let evidence = Usage::default().finish();
        serde_json::to_value(RunReport {
            kind: "run-terminal-record",
            run_id: &self.run_id,
            trace_id: &self.trace_id,
            started_at: &self.start.at,
            ended_at: &self.end.at,
            duration_ms: (self.end.monotonic_ms - self.start.monotonic_ms).max(0.0),
            status: Status::Error,
            usage: UsageReport::new(&evidence, &[]),
            model_calls: &[],
            tool_source_snapshots: &[],
            operation_counts: OperationCounts::default(),
            errors: json!([{"code": code}]),
            delivery: Delivery::disabled(),
        })
        .map_err(WireFault::Output)
    }
}

impl JsonSession {
    pub(super) fn publish_rejection<T>(
        &mut self,
        mut host: Box<Host>,
        (code, message): (&'static str, String),
        emit: impl FnOnce(publication::Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let clock = host.admission.take();
        self.lifecycle = Some(host);
        let report = clock
            .ok_or(WireFault::Run(super::Fault::CompletionOrder))?
            .rejection(code)?;
        emit(publication::Publication::admission_rejection(code, message, report))
    }
}

pub(super) fn admission_fault(error: AdmissionFault) -> WireFault {
    use AdmissionFault::{Lifecycle, PromptBlocked, ReceiptOrder, Registry};
    match error {
        Registry(_) | ReceiptOrder => WireFault::Run(Fault::CompletionOrder),
        Lifecycle(error) => wire_fault(error),
        PromptBlocked(message) => WireFault::Run(Fault::LifecycleStopped { message }),
    }
}

fn wire_fault(error: crate::run_engine::lifecycle_hooks::session::Fault) -> WireFault {
    use crate::run_engine::lifecycle_hooks::session::Fault as State;
    let fault = match error {
        State::Order => Fault::CompletionOrder,
        State::Stopped(message) => Fault::LifecycleStopped { message },
        State::RouteDenied(message) => Fault::LifecycleRouteDenied { message },
    };
    WireFault::Run(fault)
}
