//! The resident host supplies provider reads. The same attempt, ledger and
//! checkpoint continuation serve both automatic and wire-triggered summaries.
use super::{Completion, Fault, JsonSession, ModelRecord, Publication, Stamp, WireFault};
use super::{hooks::Hook, resident::Candidate, review::Review};
use crate::run_engine::{
    EffectId, ModelFailure,
    agent::{CallTiming, Chunk, Error, Event, ModelRequest, Moment, Receipts, RequestTemplate, Session},
    session::{ModelTiming, model_call::record},
};
use crate::run_engine::{agent::HookBatch, lifecycle_hooks::compact::Action};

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
            let (code, message) = super::CompactionDecision::model_timeout(limit.as_millis());
            return Error::model(code, message);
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

/// The candidate or committed checkpoint associated with one handler batch.
pub struct SummaryHook {
    review: Review,
    before: Option<Candidate>,
}

/// The next handler, provider operation, or maintenance receipt.
pub enum SummaryAction {
    /// A pending handler wave. Return its receipt to Maintenance::resume_hook.
    Hook(Box<(HookBatch, SummaryHook)>),
    /// A completed, skipped or refused operation.
    Ready(Receipts),
    /// Estimate missing summary usage before admitting the checkpoint.
    Estimate(EffectId, Box<crate::run_engine::agent::EstimateUsage>),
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
        let Some(candidate) = self.state.candidate(template, (identity, now.clone(), trigger), None)? else {
            return Ok((Vec::new(), SummaryAction::Ready(receipt(id, now, false))));
        };
        if let Some(hook) = self.state.compact_wave(trigger, false) {
            let (batch, review) = self.state.review(id, hook, (None, None))?;
            let pending = SummaryHook {
                review,
                before: Some(candidate),
            };
            return Ok((Vec::new(), SummaryAction::Hook(Box::new((batch, pending)))));
        }
        self.admit(id, candidate, (now, String::new()))
    }

    /// Check one handler batch before starting the model or returning to the original run.
    pub fn resume_hook(
        &mut self,
        work: SummaryHook,
        reply: Completion,
        now: Moment,
    ) -> Result<(Vec<Event>, SummaryAction), Error> {
        let id = work.review.id;
        let action = work.review.settle(self.state, reply)?;
        if let (Action::Proceed(instructions), Some(candidate)) = (action, work.before) {
            return self.admit(id, candidate, (now, instructions));
        }
        Ok((Vec::new(), SummaryAction::Ready(receipt(id, now, false))))
    }

    fn admit(
        &mut self,
        id: EffectId,
        candidate: Candidate,
        (now, instructions): (Moment, String),
    ) -> Result<(Vec<Event>, SummaryAction), Error> {
        let prepared = self.state.prepare_candidate(candidate, instructions)?;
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
            let Finished { events: mut end, .. } =
                self.state.end_resident_summary(&now.clone().into(), Some(failure))?;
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

    /// Charge an attempt for a host without post-compaction registrations.
    /// Hosts accepting those registrations use finish_with_hooks.
    pub fn finish(
        &mut self,
        read: SummaryRead,
        timing: CallTiming,
        now: Moment,
    ) -> Result<(Vec<Event>, Receipts), Error> {
        let (events, action) = self.finish_with_hooks(read, timing, now)?;
        let SummaryAction::Ready(receipts) = action else {
            return Err(Error::host("pending compaction callbacks require finish_with_hooks"));
        };
        Ok((events, receipts))
    }

    /// Charge the attempt and issue PostCompact only for a committed summary.
    pub fn finish_with_hooks(
        &mut self,
        read: SummaryRead,
        timing: CallTiming,
        now: Moment,
    ) -> Result<(Vec<Event>, SummaryAction), Error> {
        let id = read.id;
        self.restore(read);
        let stamp: Stamp = now.clone().into();
        let report = self.state.summary_record(timing.end(stamp.clone()), false)?;
        let bill = match self.state.begin_summary_bill(Some(report))? {
            super::usage::Admission::Estimate(milliseconds) => {
                let due = self.state.summary_estimate(milliseconds)?.owned();
                return Ok((Vec::new(), SummaryAction::Estimate(id, due)));
            }
            super::usage::Admission::Settled(bill) => bill,
        };
        self.after_usage(id, now, bill.refusal)
    }

    /// Settle the pending estimator and apply the same admission rule as for an ordinary receipt.
    pub fn resume_estimate(&mut self, id: EffectId, receipts: Receipts) -> Result<(Vec<Event>, SummaryAction), Error> {
        let (reply, now) = receipts.into_estimation()?;
        let bill = self.state.resume_summary_bill(reply)?;
        self.after_usage(id, now, bill.refusal)
    }

    fn after_usage(
        &mut self,
        id: EffectId,
        now: Moment,
        refusal: Option<ModelFailure>,
    ) -> Result<(Vec<Event>, SummaryAction), Error> {
        let stamp = now.clone().into();
        let before = self.history_len();
        let Finished { failed, events, post } = self.state.end_resident_summary(&stamp, refusal)?;
        // A checkpoint replaces the prefix by one row. Keep this turn's surviving messages.
        if !failed {
            *self.boundary = self
                .boundary
                .saturating_sub(before.saturating_sub(self.history_len()))
                .max(1);
        }
        if let Some((hook, summary)) = post {
            let (batch, review) = self.state.review(id, hook, (None, Some(summary)))?;
            let pending = SummaryHook { review, before: None };
            return Ok((events, SummaryAction::Hook(Box::new((batch, pending)))));
        }
        Ok((events, SummaryAction::Ready(receipt(id, now, failed))))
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

struct Finished {
    failed: bool,
    events: Vec<Event>,
    post: Option<(Hook, String)>,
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
        } else if let Some(report) = self.compaction.as_mut().and_then(|c| c.pending_usage.take()) {
            self.count_failed_summary(Some(report));
        }
        Ok((self.maintenance_delivery(&notice, &now.at)?.typed, None))
    }

    pub(super) fn summary_record(&mut self, timing: ModelTiming, interrupted: bool) -> Result<ModelRecord, WireFault> {
        let work = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let end = work
            .summary
            .summary_end(timing.transport.as_ref(), interrupted)
            .map_err(WireFault::Run)?;
        let ids = self
            .active
            .as_deref()
            .map_or((work.attempt.id.as_str(), work.attempt.id.as_str()), |active| {
                (active.run_id.as_str(), active.report_trace_id.as_str())
            });
        Ok(record(ids, (&work.provider, &work.model), timing, &end))
    }

    fn end_resident_summary(&mut self, stamp: &Stamp, refusal: Option<ModelFailure>) -> Result<Finished, WireFault> {
        let (result, event) = if let Some(failure) = refusal {
            let work = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
            self.failed_summary(work.attempt, stamp, failure)
        } else {
            self.settle_summary(stamp, None)?
        };
        let delivery = self.maintenance_delivery(&event, &stamp.at)?;
        let failed = matches!(result, Publication::Failed { .. });
        let post = match result {
            Publication::Done {
                hook: Some(hook),
                checkpoint,
                ..
            } => Some((hook, checkpoint.summary)),
            _ => None,
        };
        Ok(Finished {
            failed,
            events: delivery.typed,
            post,
        })
    }
}
