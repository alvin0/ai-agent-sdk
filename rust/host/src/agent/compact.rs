//! One foreground summary, with a deadline covering the complete provider stream.
use super::{Resources, Session, cancellation::Signals, work::Work};
use crate::{Compacted, Error};
use std::time::Duration;

impl Session {
    /// Replace an eligible prefix by a shorter checkpoint from this session's provider.
    /// Returns None without dispatching the provider when there is no eligible prefix.
    pub async fn compact(&mut self, timeout: Duration) -> Result<Option<Compacted>, Error> {
        let host = &self.resources;
        let permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let mut signals = Signals::default();
        signals.start(Some(host.requests.summary_timeout(timeout)))?;
        signals.parent = permit.as_ref().map(|permit| permit.signal());
        signals.check()?;
        let prepared = self
            .state
            .begin_compaction(&host.requests, host.identity::<16>()?, host.clock.now())?;
        let Some(prepared) = prepared else {
            return Ok(None);
        };
        drive(host, &mut signals, timeout, prepared).await.map(Some)
    }
}

pub(super) async fn drive(
    host: &Resources,
    signals: &mut Signals,
    timeout: Duration,
    (mut request, mut pending): (ModelRequest, crate::core::run_engine::agent::Summarizing<'_>),
) -> Result<Compacted, Error> {
    let previous = std::mem::replace(&mut signals.local, request.cancel.clone());
    let result = async {
        signals.check()?;
        pending.track_attempts(&mut request, host.clock.clone());
        let mut stream = host.summary.stream(request);
        loop {
            let item = tokio::select! {
                biased;
                error=signals.interrupted()=>return Err(host.requests.summary_interruption(error, Some(timeout))),
                item=stream.next()=>item,
            };
            let Some(chunk) = item else { break };
            pending.push(chunk?)?;
        }
        Ok(())
    }
    .await;
    signals.local = previous;
    if let Err(error) = result {
        return Err(pending.fail(host.clock.now(), error));
    }
    pending.commit(host.clock.now())
}

use crate::{
    ModelRequest, ModelStream,
    core::run_engine::{
        EffectId,
        agent::{CallTiming, Event, Maintenance, Moment, Receipts, SummaryAction, SummaryRead},
    },
};

/// Kept on the reader so dropping a single next future never restarts a provider.
pub(super) struct Summary {
    reader: SummaryRead,
    request: Option<ModelRequest>,
    timing: Option<CallTiming>,
    provider: Provider,
}

#[derive(Default)]
struct Provider {
    stream: Option<ModelStream>,
    deadline: Signals,
}

impl Drop for Provider {
    fn drop(&mut self) {
        if self.stream.is_some() {
            self.deadline.local.cancel("summary dropped");
        }
    }
}

impl Summary {
    fn new(request: ModelRequest, reader: SummaryRead) -> Self {
        Self {
            reader,
            request: Some(request),
            timing: None,
            provider: Provider::default(),
        }
    }

    pub(super) fn stop(self, mut state: Maintenance, reason: &str) -> (Option<CallTiming>, bool) {
        self.provider.deadline.local.cancel(reason);
        state.restore(self.reader);
        (self.timing, self.provider.stream.is_some())
    }

    pub(super) async fn perform(&mut self, host: &Resources, signals: &Signals) -> Result<(), Error> {
        if let Some(mut request) = self.request.take() {
            self.provider.deadline.start(request.limits.model_timeout)?;
            self.provider.deadline.local = request.cancel.clone();
            self.timing = Some(host.timing(&mut request)?);
            self.provider.stream = Some(host.summary.stream(request));
        }
        let stream = self
            .provider
            .stream
            .as_mut()
            .ok_or_else(|| Error::host("summary not open"))?;
        let call = self
            .timing
            .as_mut()
            .ok_or_else(|| Error::host("missing summary timing"))?;
        loop {
            let item = tokio::select! {
                biased;
                error = signals.interrupted() => return Err(error),
                error = self.provider.deadline.interrupted() => {
                    Some(Err(host.requests.summary_interruption(error, None)))
                },
                item = stream.next() => item,
            };
            let Some(chunk) = item else { break };
            if let Ok(fact) = &chunk {
                call.observe(fact, host.clock.now().elapsed_ms);
            }
            if !self.reader.push(chunk)? {
                self.provider.deadline.local.cancel("summary stopped");
                break;
            }
        }
        self.provider.stream = None;
        Ok(())
    }
}

impl Work {
    pub(super) fn prepare_summary(
        &mut self,
        id: EffectId,
        mut state: Maintenance<'_>,
        host: &Resources,
    ) -> Result<(Vec<Event>, Option<Receipts>), Error> {
        let template = self.template.as_ref().unwrap_or(&host.requests);
        let (events, action) = state.prepare(id, template, (host.identity::<16>()?, host.clock.now()))?;
        match action {
            SummaryAction::Ready(receipts) => Ok((events, Some(receipts))),
            SummaryAction::Read(operation) => {
                let (request, reader) = *operation;
                self.summary = Some(Box::new(Summary::new(request, reader)));
                Ok((events, None))
            }
        }
    }

    pub(super) fn finish_summary(
        &mut self,
        mut state: Maintenance<'_>,
        now: Moment,
    ) -> Result<(Vec<Event>, Receipts), Error> {
        let summary = self.summary.take().ok_or_else(|| Error::host("missing summary"))?;
        let timing = summary.timing.ok_or_else(|| Error::host("missing summary timing"))?;
        state.finish(summary.reader, timing, now)
    }
}
