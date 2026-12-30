//! The resident host supplies provider reads. The same attempt, ledger and
//! checkpoint continuation serve both automatic and wire-triggered summaries.
use super::{Completion, Fault, JsonSession, ModelRecord, Publication, Stamp, WireFault};
use crate::run_engine::{
    EffectId, ModelFailure,
    agent::{CallTiming, Chunk, Error, Event, ModelRequest, Moment, Receipts, RequestTemplate, Session},
    session::{ModelTiming, model_call::model_call},
};

impl RequestTemplate {
    /// Attribute a local deadline to the summary only when its own timeout elapsed first.
    pub fn summary_interruption(&self, error: Error, outer: Option<std::time::Duration>) -> Error {
        let deadline = self
            .definition
            .compaction
            .as_ref()
            .and_then(|policy| policy.summary_timeout);
        if let Some(limit) = deadline
            && outer.is_none_or(|other| limit <= other)
            && error == Error::deadline()
        {
            return Error::model("MODEL_TIMEOUT", super::host::timeout_message(limit.as_millis()));
        }
        error
    }
}

/// Exclusive access to the maintenance part of a session or a team member.
pub struct Maintenance<'a> {
    state: &'a mut JsonSession,
    boundary: &'a mut usize,
    owner: Option<super::SummaryOwner<'a>>,
}

/// The host carries just the bounded stream parser across provider waits.
pub struct SummaryRead {
    id: EffectId,
    round: super::Round,
}

/// The selected provider operation, or an immediate maintenance receipt.
pub enum SummaryAction {
    /// A skipped or refused operation.
    Ready(Receipts),
    /// One admitted summary stream.
    Read(Box<(ModelRequest, SummaryRead)>),
}

impl SummaryRead {
    /// Consume a summary provider read. False asks the host to stop reading.
    pub fn push(&mut self, item: Result<Chunk, Error>) -> Result<bool, Error> {
        let more = item.is_ok();
        match self.round.push_summary(item) {
            Ok(()) => Ok(more),
            Err(Error::Model { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

impl Session {
    /// Borrow the session's current maintenance continuation.
    pub fn maintenance(&mut self) -> Maintenance<'_> {
        Maintenance::new(&mut self.state, &mut self.boundary, None)
    }
}

impl<'a> Maintenance<'a> {
    pub(in crate::run_engine::session) fn new(
        state: &'a mut JsonSession,
        boundary: &'a mut usize,
        owner: Option<super::SummaryOwner<'a>>,
    ) -> Self {
        Self { state, boundary, owner }
    }

    /// Resolve an outstanding maintenance effect. Publish events before polling the provider.
    pub fn prepare(
        &mut self,
        id: EffectId,
        template: &RequestTemplate,
        (seed, now): (String, Moment),
    ) -> Result<(Vec<Event>, SummaryAction), Error> {
        let trigger = self
            .state
            .active
            .as_ref()
            .and_then(|active| active.run.maintenance_trigger())
            .ok_or_else(|| Error::host("unexpected maintenance effect"))?;
        let identity = crate::run_engine::trace::compaction_id(&seed);
        let prepared = self
            .state
            .resident_summary(template, (identity, now.clone(), trigger))?;
        let Some((model, notice)) = prepared else {
            return Ok((Vec::new(), SummaryAction::Ready(receipt(id, now, false))));
        };
        let mut events = self.state.maintenance_delivery(&notice, &now.at)?.typed;
        let work = self
            .state
            .compaction
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(failure) = work.admit_summary(work.request_bytes, self.owner.take(), &now.clone().into())? {
            let (_, mut end) = self.state.end_resident_summary(&now.clone().into(), Some(failure))?;
            events.append(&mut end);
            return Ok((events, SummaryAction::Ready(receipt(id, now, true))));
        }
        let read = SummaryRead {
            id,
            round: std::mem::take(&mut work.summary),
        };
        Ok((events, SummaryAction::Read(Box::new((model, read)))))
    }

    /// Return the parser before interrupting the run so that partial usage is billed.
    pub fn restore(&mut self, read: SummaryRead) {
        if let Some(work) = &mut self.state.compaction {
            work.summary = read.round;
        }
    }

    /// Charge the attempt and return the receipt through the original session or team.
    pub fn finish(
        &mut self,
        read: SummaryRead,
        timing: CallTiming,
        now: Moment,
    ) -> Result<(Vec<Event>, Receipts), Error> {
        let id = read.id;
        self.restore(read);
        let stamp: Stamp = now.clone().into();
        let report = self.state.summary_record(timing.end(stamp.clone()), false)?;
        let refusal = self.state.charge_summary(Some(report));
        let before = self.history_len();
        let (failed, events) = self.state.end_resident_summary(&stamp, refusal)?;
        // A checkpoint replaces the prefix by one row. Keep this turn's surviving messages.
        if !failed {
            *self.boundary = self
                .boundary
                .saturating_sub(before.saturating_sub(self.history_len()))
                .max(1);
        }
        Ok((events, receipt(id, now, failed)))
    }

    fn history_len(&self) -> usize {
        self.state
            .active
            .as_ref()
            .map_or_else(|| self.state.history.len(), |a| a.run.history.len())
    }
}

fn receipt(id: EffectId, at: Moment, failed: bool) -> Receipts {
    Receipts {
        estimate: None,
        replies: vec![Completion::MaintenanceComplete { id, failed }],
        at,
        model: None,
    }
}

impl JsonSession {
    pub(in crate::run_engine::session) fn interrupt_summary(
        &mut self,
        model: Option<CallTiming>,
        now: &Moment,
        reason: &str,
    ) -> Result<(Vec<Event>, Option<CallTiming>), Error> {
        let Some(work) = &self.compaction else {
            return Ok((Vec::new(), model));
        };
        let notice = work.attempt.failed(reason);
        if let Some(timing) = model {
            let report = self.summary_record(timing.end(now.clone().into()), true)?;
            self.count_failed_summary(Some(report));
        }
        Ok((self.maintenance_delivery(&notice, &now.at)?.typed, None))
    }

    fn summary_record(&mut self, timing: ModelTiming, interrupted: bool) -> Result<ModelRecord, WireFault> {
        let work = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let end = work
            .summary
            .summary_end(timing.transport.as_ref(), interrupted)
            .map_err(WireFault::Run)?;
        let mut report = model_call(active, timing, &end);
        report.provider = Some(work.provider.clone());
        report.model = Some(work.model.clone());
        Ok(report)
    }

    fn end_resident_summary(
        &mut self,
        stamp: &Stamp,
        refusal: Option<ModelFailure>,
    ) -> Result<(bool, Vec<Event>), WireFault> {
        let (result, event) = if let Some(failure) = refusal {
            let work = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            self.failed_summary(work.attempt, stamp, failure)
        } else {
            self.settle_summary(stamp, None)?
        };
        let delivery = self.maintenance_delivery(&event, &stamp.at)?;
        Ok((matches!(result, Publication::Failed { .. }), delivery.typed))
    }
}
