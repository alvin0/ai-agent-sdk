//! Admit the summary report before releasing maintenance's model gate.
use super::{Fault, JsonSession, MaintenanceReceipt, ModelFailure, ModelRecord, Publication, Stamp, WireFault, encode};
use crate::run_engine::session::usage_policy::Reply;
use crate::run_engine::{
    report::Status,
    token_budget::unavailable,
    usage_policy::{self, Action, Estimate, Requirement},
};

pub(super) enum Admission {
    Estimate(u32),
    Settled(SummaryBill),
}

pub(super) struct SummaryBill {
    pub(super) refusal: Option<ModelFailure>,
    estimated: Option<Box<ModelRecord>>,
}

impl JsonSession {
    pub(super) fn admit_summary_usage(
        &mut self,
        report: Option<ModelRecord>,
        stamp: &Stamp,
    ) -> Result<String, WireFault> {
        if self.active.is_none() && self.operation.is_none() {
            return self.complete_unbilled(stamp);
        }
        match self.begin_summary_bill(report)? {
            Admission::Estimate(milliseconds) => {
                let request = self.summary_estimate(milliseconds)?;
                encode(&Publication::EstimateUsage {
                    report: request.report,
                    milliseconds,
                })
            }
            Admission::Settled(bill) => self.finish_summary_usage(bill, stamp),
        }
    }

    pub(super) fn begin_summary_bill(&mut self, report: Option<ModelRecord>) -> Result<Admission, WireFault> {
        let action = self
            .config
            .usage_policy
            .as_ref()
            .zip(report.as_ref())
            .map_or(Action::Preserve, |(config, report)| config.action(report));
        match action {
            Action::Estimate { milliseconds } => {
                let summary = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
                summary.pending_usage = report;
                Ok(Admission::Estimate(milliseconds))
            }
            Action::Require | Action::Preserve => {
                let required = (action == Action::Require).then(|| Requirement::failed(None));
                self.settle_summary_bill(report, required).map(Admission::Settled)
            }
        }
    }

    pub(super) fn summary_estimate(
        &self,
        milliseconds: u32,
    ) -> Result<super::super::usage_policy::Request<'_>, WireFault> {
        let report = self
            .compaction
            .as_ref()
            .and_then(|c| c.pending_usage.as_ref())
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(super::super::usage_policy::Request { report, milliseconds })
    }

    pub(super) fn accept_summary_usage(&mut self, reply: Reply, stamp: &Stamp) -> Result<String, WireFault> {
        if let Estimate::Cancelled { message, .. } = &reply.estimate {
            let report = self.take_summary_report(&reply.model_call_id)?;
            self.count_failed_summary(Some(report));
            let active = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            return self.summary_failed(active.attempt, stamp, ModelFailure::aborted(message.clone()));
        }
        let bill = self.resume_summary_bill(reply)?;
        self.finish_summary_usage(bill, stamp)
    }

    fn take_summary_report(&mut self, id: &str) -> Result<ModelRecord, WireFault> {
        let pending = &mut self
            .compaction
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .pending_usage;
        if pending.as_ref().is_none_or(|report| report.model_call_id != id) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        pending.take().ok_or(WireFault::Run(Fault::CompletionOrder))
    }

    pub(super) fn resume_summary_bill(&mut self, reply: Reply) -> Result<SummaryBill, WireFault> {
        let mut report = self.take_summary_report(&reply.model_call_id)?;
        let required = match usage_policy::apply(&mut report, reply.estimate) {
            Ok(estimated) => {
                report.estimated = Some(estimated);
                None
            }
            Err(error) => Some(Requirement::failed(Some(error))),
        };
        self.settle_summary_bill(Some(report), required)
    }

    fn settle_summary_bill(
        &mut self,
        report: Option<ModelRecord>,
        required: Option<Requirement>,
    ) -> Result<SummaryBill, WireFault> {
        let mut report = report;
        if let Some(row) = &mut report {
            row.usage_required = required.is_some();
        }
        let mut refusal = self.summary_usage_refusal(report.as_ref(), required)?;
        if self.active.is_none() {
            let estimated = report.filter(|r| r.estimated.is_some()).map(Box::new);
            return Ok(SummaryBill { refusal, estimated });
        }
        if let Some(message) = self.summary_refusal(report.as_ref()) {
            refusal = Some(ModelFailure::local("LEDGER_LIMIT_EXCEEDED", message));
        } else {
            self.record_summary_call(report);
        }
        Ok(SummaryBill {
            refusal,
            estimated: None,
        })
    }

    fn summary_usage_refusal(
        &mut self,
        report: Option<&ModelRecord>,
        required: Option<Requirement>,
    ) -> Result<Option<ModelFailure>, WireFault> {
        let Some(report) = report else { return Ok(None) };
        let refusal = if let Some(requirement) = required {
            if let Some(active) = self.active.as_mut() {
                active.require_usage(requirement)?;
            }
            Some(ModelFailure::local(
                "USAGE_REQUIRED",
                "compaction model usage is required by the configured run policy".into(),
            ))
        } else if self.config.max_total_tokens.is_some() && unavailable(report).is_some() {
            if let Some(active) = self.active.as_mut()
                && let Some(budget) = &mut active.run.budget.tokens
            {
                active.run.token_stop = budget.record_summary(report);
            }
            Some(ModelFailure::local(
                "USAGE_UNAVAILABLE",
                "compaction model usage is unavailable for the configured budget".into(),
            ))
        } else {
            None
        };
        // An existing provider failure keeps its diagnostic. The usage decision still stops the run.
        Ok(refusal.filter(|_| report.status == Status::Success))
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

    fn complete_unbilled(&mut self, stamp: &Stamp) -> Result<String, WireFault> {
        self.finish_summary_usage(
            SummaryBill {
                refusal: None,
                estimated: None,
            },
            stamp,
        )
    }

    fn finish_summary_usage(&mut self, bill: SummaryBill, stamp: &Stamp) -> Result<String, WireFault> {
        if self
            .compaction
            .as_ref()
            .is_some_and(|work| work.closed_stream.is_some())
        {
            return self.finish_closed_stream(stamp);
        }
        if let Some(failure) = bill.refusal {
            let work = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            return self.summary_failed(work.attempt, stamp, failure);
        }
        self.complete_summary(stamp, bill.estimated)
    }

    pub(super) fn finish_closed_stream(&mut self, stamp: &Stamp) -> Result<String, WireFault> {
        let work = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let message = work.closed_stream.ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let notice = work.attempt.failed(&message);
        self.compaction_failed(work.attempt.id, stamp.at.clone(), message)?;
        self.record_maintenance_receipt(MaintenanceReceipt::Failed);
        self.report_failed_summary();
        self.publish_maintenance(&Publication::Cancelled, notice, stamp)
    }
}
