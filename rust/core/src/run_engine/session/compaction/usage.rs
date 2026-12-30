//! Admit the summary report before releasing maintenance's model gate.
use super::{Fault, JsonSession, ModelRecord, Publication, Stamp, WireFault, encode};
use crate::run_engine::session::usage_policy::Reply;
use crate::run_engine::{
    report::Coverage,
    usage_policy::{self, Action, Estimate, Requirement},
};

impl JsonSession {
    pub(super) fn admit_summary_usage(
        &mut self,
        report: Option<ModelRecord>,
        stamp: &Stamp,
    ) -> Result<String, WireFault> {
        let action = self
            .config
            .usage_policy
            .as_ref()
            .zip(report.as_ref())
            .map(|(config, report)| config.action(report));
        match action {
            Some(Action::Estimate { milliseconds }) => {
                let summary = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
                let report = summary
                    .pending_usage
                    .insert(report.ok_or(WireFault::Run(Fault::CompletionKind))?);
                encode(&Publication::EstimateUsage { report, milliseconds })
            }
            Some(Action::Require) => {
                if let Some(active) = self.active.as_mut() {
                    active.require_usage(Requirement::failed(None))?;
                    self.finish_summary_usage(report, stamp)
                } else {
                    self.fail_manual_usage(stamp)
                }
            }
            Some(Action::Preserve) | None => self.finish_summary_usage(report, stamp),
        }
    }

    pub(super) fn accept_summary_usage(&mut self, reply: Reply, stamp: &Stamp) -> Result<String, WireFault> {
        let summary = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if summary
            .pending_usage
            .as_ref()
            .is_none_or(|report| report.model_call_id != reply.model_call_id)
        {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let mut report = summary
            .pending_usage
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Estimate::Cancelled { message, .. } = &reply.estimate {
            let attempt = self
                .compaction
                .take()
                .ok_or(WireFault::Run(Fault::CompletionOrder))?
                .attempt;
            self.count_failed_summary(Some(report));
            return self.summary_failed(
                attempt,
                stamp,
                crate::run_engine::ModelFailure::aborted(message.clone()),
            );
        }
        match usage_policy::apply(&mut report, reply.estimate) {
            Ok(estimated) => report.estimated = Some(estimated),
            Err(fault) => {
                if let Some(active) = self.active.as_mut() {
                    active.require_usage(Requirement::failed(Some(fault)))?;
                } else {
                    return self.fail_manual_usage(stamp);
                }
            }
        }
        self.finish_summary_usage(Some(report), stamp)
    }

    fn fail_manual_usage(&mut self, stamp: &Stamp) -> Result<String, WireFault> {
        let attempt = self
            .compaction
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .attempt;
        let fault = crate::accounting::policy::UsageDiagnostic::Required;
        self.summary_failed(
            attempt,
            stamp,
            crate::run_engine::ModelFailure::local(fault.code(), fault.message().into()),
        )
    }

    /// The run's ledger counts a summary too. One that exceeds a cap fails the
    /// compaction, and the run goes on without it.
    fn summary_refusal(&mut self, report: Option<&ModelRecord>) -> Option<String> {
        let active = self.active.as_mut()?;
        report?;
        active.run.ledger.finish_model(active.model_calls.len(), report);
        active.run.ledger.take_refusal()
    }

    /// The compaction has failed already. A call beyond a cap leaves no evidence.
    pub(super) fn count_failed_summary(&mut self, report: Option<ModelRecord>) {
        if self.summary_refusal(report.as_ref()).is_none() {
            self.record_summary_call(report);
        }
    }

    fn finish_summary_usage(&mut self, report: Option<ModelRecord>, stamp: &Stamp) -> Result<String, WireFault> {
        if self.active.is_none() {
            let estimated = report.filter(|record| record.estimated.is_some()).map(Box::new);
            return self.complete_summary(stamp, estimated);
        }
        if let Some(failure) = self.charge_summary(report) {
            let work = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            return self.summary_failed(work.attempt, stamp, failure);
        }
        self.complete_summary(stamp, None)
    }

    pub(super) fn charge_summary(&mut self, report: Option<ModelRecord>) -> Option<crate::run_engine::ModelFailure> {
        if let Some(active) = &mut self.active
            && let Some(report) = &report
            && !matches!(report.coverage, Coverage::Complete | Coverage::NotApplicable)
            && let Some(budget) = &mut active.run.budget.tokens
        {
            active.run.token_stop = budget.record_summary(report);
        }
        if let Some(refusal) = self.summary_refusal(report.as_ref()) {
            return Some(crate::run_engine::ModelFailure::local("LEDGER_LIMIT_EXCEEDED", refusal));
        }
        self.record_summary_call(report);
        None
    }
}
