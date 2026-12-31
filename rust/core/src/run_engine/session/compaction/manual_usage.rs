//! Runtime sessions bind a ledger to a manual summary. Plain sessions only collect provider counters.
use super::{
    Summarizing,
    usage::{Admission, SummaryBill},
};
use crate::run_engine::agent::{CallTiming, Error, EstimateUsage, Moment, Receipts, Usage};

impl SummaryBill {
    fn admit(self) -> Result<(), Error> {
        match self.refusal {
            Some(failure) => Err(Error::model(failure.code, failure.message)),
            None => Ok(()),
        }
    }
}

impl Summarizing<'_> {
    /// Apply a runtime's manual usage policy before replacing any messages.
    /// Plain sessions omit this step. By default an incomplete bill fails only under a token limit.
    pub fn check_usage(&mut self, timing: CallTiming, now: Moment) -> Result<Option<Box<EstimateUsage>>, Error> {
        let report = self.session.summary_record(timing.end(now.into()), false)?;
        let pending = self
            .session
            .compaction
            .as_mut()
            .ok_or_else(|| Error::host("no pending summary"))?;
        pending.manual_bill = Some((Usage::from(&report.reported), report.authoritative));
        match self.session.begin_summary_bill(Some(report))? {
            Admission::Estimate(milliseconds) => Ok(Some(self.session.summary_estimate(milliseconds)?.owned())),
            Admission::Settled(bill) => bill.admit().map(|()| None),
        }
    }

    /// Admit the estimate requested for this manual summary. A failed callback refuses the checkpoint.
    pub fn accept_estimate(&mut self, receipts: Receipts) -> Result<(), Error> {
        let (reply, _) = receipts.into_estimation()?;
        self.session.resume_summary_bill(reply)?.admit()
    }
}
