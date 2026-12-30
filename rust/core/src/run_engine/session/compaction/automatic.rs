//! The resident host supplies provider reads. The same attempt, ledger and
//! checkpoint continuation serve both automatic and wire-triggered summaries.
use super::{Completion, Fault, JsonSession, ModelRecord, Publication, Stamp, WireFault};
use crate::run_engine::{
    EffectId, ModelFailure,
    agent::{CallTiming, Chunk, Error, Event, ModelRequest, Moment, Packet, Receipts, RequestTemplate, Session},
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

impl Session {
    /// Resolve an outstanding maintenance effect. Deliver events before opening the optional request.
    pub fn maintain(
        &mut self,
        id: EffectId,
        template: &RequestTemplate,
        (seed, now): (String, Moment),
    ) -> Result<(Packet, Option<ModelRequest>), Error> {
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
            return Ok((self.release_maintenance(id, now, (false, Vec::new()))?, None));
        };
        let mut events = self.state.maintenance_delivery(&notice, &now.at)?.typed;
        if let Some(work) = &self.state.compaction
            && let Some(failure) = work.request_error(work.request_bytes)?
        {
            let (_, mut end) = self.state.end_resident_summary(&now.clone().into(), Some(failure))?;
            events.append(&mut end);
            return Ok((self.release_maintenance(id, now, (true, events))?, None));
        }
        Ok((
            Packet {
                effects: Vec::new(),
                events,
                model_wait_ms: None,
                end: None,
            },
            Some(model),
        ))
    }

    /// Consume a summary provider read. False asks the host to stop reading.
    pub fn summary_read(&mut self, item: Result<Chunk, Error>) -> Result<bool, Error> {
        let more = item.is_ok();
        match self.state.push_summary(item) {
            Ok(()) => Ok(more),
            Err(Error::Model { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Settle a dispatched summary and release the original continuation.
    pub fn summary_complete(&mut self, id: EffectId, timing: CallTiming, now: Moment) -> Result<Packet, Error> {
        let stamp: Stamp = now.clone().into();
        let report = self.state.summary_record(timing.end(stamp.clone()), false)?;
        let refusal = self.state.charge_summary(Some(report));
        let before = self.history().len();
        let result = self.state.end_resident_summary(&stamp, refusal)?;
        // The checkpoint replaces the prefix by one row. Keep only this turn's surviving messages.
        if !result.0 {
            self.boundary = self
                .boundary
                .saturating_sub(before.saturating_sub(self.history().len()))
                .max(1);
        }
        self.release_maintenance(id, now, result)
    }

    fn release_maintenance(
        &mut self,
        id: EffectId,
        now: Moment,
        (failed, events): (bool, Vec<Event>),
    ) -> Result<Packet, Error> {
        let mut packet = self.resume(Receipts {
            replies: vec![Completion::MaintenanceComplete { id, failed }],
            at: now,
            model: None,
        })?;
        packet.events.splice(..0, events);
        Ok(packet)
    }

    pub(in crate::run_engine::session) fn interrupt_summary(
        &mut self,
        model: Option<CallTiming>,
        now: &Moment,
        reason: &str,
    ) -> Result<(Vec<Event>, Option<CallTiming>), Error> {
        let Some(work) = &self.state.compaction else {
            return Ok((Vec::new(), model));
        };
        let notice = work.attempt.failed(reason);
        if let Some(timing) = model {
            let report = self.state.summary_record(timing.end(now.clone().into()), true)?;
            self.state.count_failed_summary(Some(report));
        }
        Ok((self.state.maintenance_delivery(&notice, &now.at)?.typed, None))
    }
}

impl JsonSession {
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
