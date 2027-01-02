//! One foreground summary, with a deadline covering the complete provider stream.
use super::{Resources, Session, cancellation::Signals, estimation::Estimation, work::Work};
use crate::{Compacted, Error};
use std::time::Duration;

impl Resources {
    fn summary_client(&self, route: &str) -> Result<std::sync::Arc<dyn crate::Model>, Error> {
        if self.requests.summary_route() == route {
            return self
                .summary
                .clone()
                .ok_or_else(|| Error::host("summary outside a model run"));
        }
        self.providers
            .resolve(route)
            .ok_or_else(|| Error::config(format!("no model provider registered for {route}")))
    }

    fn summary_model(&self) -> Result<&dyn crate::Model, Error> {
        self.summary
            .as_deref()
            .ok_or_else(|| Error::host("summary outside a model run"))
    }
}

impl Session {
    /// Replace an eligible prefix by a shorter checkpoint from this session's provider.
    /// Returns None without dispatching the provider when there is no eligible prefix.
    pub async fn compact(&mut self, timeout: Duration) -> Result<Option<Compacted>, Error> {
        self.state.require_open()?;
        let host = &self.resources;
        let permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let mut signals = Signals::default();
        signals.start(Some(host.requests.summary_timeout(timeout)))?;
        signals.parent = permit.as_ref().map(|permit| permit.signal());
        signals.check()?;
        let discovered = if let Some(request) = self.state.compaction_skills() {
            let template = tokio::select! {
                biased;
                error = signals.interrupted() => return Err(error),
                reply = super::skills::discover(request, host.requests.clone()) => reply?,
            };
            self.state.skills_prepared();
            Some(template)
        } else {
            None
        };
        let template = discovered.as_ref().unwrap_or(&host.requests);
        let result = {
            let prepared = self
                .state
                .prepare_manual(template, (host.identity::<16>()?, host.clock.now()), |batch| {
                    fire(host, &signals, batch)
                })
                .await?;
            let Some(prepared) = prepared else {
                return Ok(None);
            };
            drive(host, &mut signals, timeout, prepared).await?
        };
        self.state
            .finish_manual(&result, |batch| fire(host, &signals, batch))
            .await?;
        Ok(Some(result))
    }
}

async fn fire(host: &Resources, signals: &Signals, batch: HookBatch) -> Result<Completion, Error> {
    signals.check()?;
    let task = host.handlers.fire(batch, None)?;
    tokio::select! {
        biased;
        error=signals.interrupted()=>Err(error),
        reply=task=>Ok(reply),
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
        let client = host.summary_client(&request.provider)?;
        let lookup = client.resolve_model(request.provider.clone(), request.model.clone(), request.cancel.clone());
        let metadata = tokio::select! {
            biased;
            error = signals.interrupted() => return Err(host.requests.summary_interruption(error, Some(timeout))),
            info = lookup => info?,
        };
        pending.admit_model(&mut request, &metadata)?;
        let mut estimate = Estimation::default();
        let mut timing = if host.owner.is_some() {
            estimate.capture(host, &request);
            Some(host.timing(&mut request)?)
        } else {
            pending.track_attempts(&mut request, host.clock.clone());
            None
        };
        let mut stream = client.stream(request);
        loop {
            let item = tokio::select! {
                biased;
                error=signals.interrupted()=>return Err(host.requests.summary_interruption(error, Some(timeout))),
                item=stream.next()=>item,
            };
            let Some(chunk) = item else { break };
            let chunk = chunk?;
            if let Some(timing) = &mut timing {
                timing.observe(&chunk, host.clock.now().elapsed_ms);
            }
            pending.push(chunk)?;
        }
        if let Some(timing) = timing
            && let Some(job) = pending.check_usage(timing, host.clock.now())?
        {
            estimate.due = Some(job);
            tokio::select! {
                biased;
                error=signals.interrupted()=>return Err(error),
                receipts=estimate.perform(host)=>pending.accept_estimate(receipts?)?,
            }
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
        Completion, EffectId,
        agent::{CallTiming, Event, HookBatch, Maintenance, Moment, Receipts, SummaryAction, SummaryHook, SummaryRead},
    },
};

/// Kept on the reader so dropping a single next future never restarts a provider.
pub(super) enum Summary {
    Read(Box<Read>),
    Hook(Box<Waiting>),
    Estimate(EffectId, Box<Estimation>, Option<Box<Receipts>>),
}

pub(super) struct Waiting {
    batch: Option<HookBatch>,
    ticket: SummaryHook,
    pending: Option<super::callbacks::Task<Completion>>,
    answer: Option<Completion>,
}

impl Summary {
    pub(super) fn stop(self, state: Maintenance, reason: &str) -> (Option<CallTiming>, bool) {
        match self {
            Self::Read(read) => read.stop(state, reason),
            Self::Hook(_) | Self::Estimate(..) => (None, false),
        }
    }

    pub(super) async fn perform(
        &mut self,
        host: &Resources,
        signals: &Signals,
        inbox: Option<&super::lifecycle::Inbox>,
    ) -> Result<(), Error> {
        let wait = match self {
            Self::Read(read) => return read.perform(host, signals).await,
            Self::Estimate(_, work, reply) => {
                return tokio::select! {
                    biased;
                    error=signals.interrupted()=>Err(error),
                    result=work.perform(host)=>{
                        *reply=Some(Box::new(result?));
                        Ok(())
                    },
                };
            }
            Self::Hook(wait) => wait,
        };
        if let Some(batch) = wait.batch.take() {
            wait.pending = Some(host.handlers.fire(batch, inbox)?);
        }
        let task = wait
            .pending
            .as_mut()
            .ok_or_else(|| Error::host("missing compaction hook"))?;
        tokio::select! {
            biased;
            error=signals.interrupted()=>return Err(error),
            receipt=task=>wait.answer=Some(receipt),
        }
        Ok(())
    }
}

pub(super) struct Read {
    reader: SummaryRead,
    billing: Estimation,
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

impl Read {
    fn new(request: ModelRequest, reader: SummaryRead) -> Self {
        Self {
            reader,
            billing: Estimation::default(),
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
            self.billing.capture(host, &request);
            self.timing = Some(host.timing(&mut request)?);
            self.provider.stream = Some(host.summary_model()?.stream(request));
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
        self.stage(events, action, Estimation::default())
    }

    fn stage(
        &mut self,
        events: Vec<Event>,
        action: SummaryAction,
        mut billing: Estimation,
    ) -> Result<(Vec<Event>, Option<Receipts>), Error> {
        match action {
            SummaryAction::Ready(receipts) => Ok((events, Some(receipts))),
            SummaryAction::Hook(operation) => {
                let (batch, ticket) = *operation;
                self.summary = Some(Summary::Hook(Box::new(Waiting {
                    batch: Some(batch),
                    ticket,
                    pending: None,
                    answer: None,
                })));
                Ok((events, None))
            }
            SummaryAction::Estimate(id, due) => {
                billing.due = Some(due);
                self.summary = Some(Summary::Estimate(id, Box::new(billing), None));
                Ok((events, None))
            }
            SummaryAction::Read(operation) => {
                let (request, reader) = *operation;
                self.summary = Some(Summary::Read(Box::new(Read::new(request, reader))));
                Ok((events, None))
            }
        }
    }

    pub(super) fn finish_summary(
        &mut self,
        mut state: Maintenance<'_>,
        now: Moment,
    ) -> Result<(Vec<Event>, Option<Receipts>), Error> {
        let summary = self.summary.take().ok_or_else(|| Error::host("missing summary"))?;
        let mut billing = Estimation::default();
        let (events, action) = match summary {
            Summary::Read(summary) => {
                let timing = summary.timing.ok_or_else(|| Error::host("missing summary timing"))?;
                billing = summary.billing;
                state.finish_with_hooks(summary.reader, timing, now)?
            }
            Summary::Estimate(id, _, reply) => {
                state.resume_estimate(id, *reply.ok_or_else(|| Error::host("missing summary estimate"))?)?
            }
            Summary::Hook(wait) => {
                let receipt = wait
                    .answer
                    .ok_or_else(|| Error::host("missing compaction hook reply"))?;
                state.resume_hook(wait.ticket, receipt, now)?
            }
        };
        self.stage(events, action, billing)
    }
}
