//! One foreground summary, with a deadline covering the complete provider stream.
use super::{Session, cancellation::Signals};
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
        let Some((mut request, mut pending)) = prepared else {
            return Ok(None);
        };
        signals.local = request.cancel.clone();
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
        pending.commit(host.clock.now()).map(Some)
    }
}

use crate::{
    ModelRequest, ModelStream,
    core::run_engine::{
        EffectId,
        agent::{CallTiming, Packet},
    },
};

/// Kept on the reader so dropping a single next future never restarts a provider.
pub(super) struct Summary {
    id: EffectId,
    request: Option<ModelRequest>,
    timing: Option<CallTiming>,
    stream: Option<ModelStream>,
    deadline: Signals,
}

impl Summary {
    pub(super) fn new(id: EffectId, request: ModelRequest) -> Self {
        Self {
            id,
            request: Some(request),
            timing: None,
            stream: None,
            deadline: Signals::default(),
        }
    }

    pub(super) fn stop(&mut self, reason: &str) -> (Option<CallTiming>, bool) {
        self.deadline.local.cancel(reason);
        (self.timing.take(), self.stream.is_some())
    }

    pub(super) async fn perform(&mut self, session: &mut Session, signals: &Signals) -> Result<Packet, Error> {
        let host = &session.resources;
        if let Some(mut request) = self.request.take() {
            self.deadline.start(request.limits.model_timeout)?;
            self.deadline.local = request.cancel.clone();
            self.timing = Some(host.timing(&mut request)?);
            self.stream = Some(host.summary.stream(request));
        }
        let stream = self.stream.as_mut().ok_or_else(|| Error::host("summary not open"))?;
        let call = self
            .timing
            .as_mut()
            .ok_or_else(|| Error::host("missing summary timing"))?;
        loop {
            let item = tokio::select! {
                biased;
                error = signals.interrupted() => return Err(error),
                error = self.deadline.interrupted() => Some(Err(host.requests.summary_interruption(error, None))),
                item = stream.next() => item,
            };
            let Some(chunk) = item else { break };
            if let Ok(fact) = &chunk {
                call.observe(fact, host.clock.now().elapsed_ms);
            }
            if !session.state.summary_read(chunk)? {
                self.deadline.local.cancel("summary stopped");
                break;
            }
        }
        self.stream = None;
        let timing = self
            .timing
            .take()
            .ok_or_else(|| Error::host("missing summary timing"))?;
        session.state.summary_complete(self.id, timing, host.clock.now())
    }
}
