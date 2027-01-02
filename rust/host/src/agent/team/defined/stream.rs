//! A pull-driven session handle. No background reader owns the session or prefetches the next event.
use super::super::progress::{RunDelivery, RunListener};
use super::{AgentTeamSession, Error, Response, Session, Shared, UserInput, resident};
use crate::{Cancel, Event, Run, core::run_engine::agent};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};
use tokio::sync::{OwnedMutexGuard, mpsc, watch};

type Configure = Box<dyn for<'a> FnOnce(Run<'a>) -> Result<Run<'a>, Error> + Send>;
type Pending = Pin<Box<dyn Future<Output = Result<Response, Error>> + Send>>;

pub(super) struct Start {
    input: UserInput,
    edits: Vec<Configure>,
    output: Option<mpsc::Sender<Event>>,
}

impl Start {
    pub(super) fn new(input: UserInput) -> Self {
        Self {
            input,
            edits: Vec::new(),
            output: None,
        }
    }
}

impl AgentTeamSession {
    /// Start a lazy event reader. Dropping it interrupts only this direct run.
    pub fn stream(&self, input: impl Into<UserInput>) -> AgentTeamRun {
        AgentTeamRun::reader(Owner::Team(self.clone()), input.into())
    }

    fn access(&self) -> Result<OwnedMutexGuard<Session>, Error> {
        let shared = &self.team.0.shared;
        let port = shared
            .state()
            .ports
            .get(&self.slot)
            .cloned()
            .ok_or(Error::Team(super::super::TeamError::Detached))?;
        let mut session = match port.try_lock_owned() {
            Ok(guard) => guard,
            Err(_) => {
                shared.state().core.busy(self.slot, false)?;
                return Err(Error::Team(super::super::TeamError::Detached));
            }
        };
        shared.state().core.deliver(self.slot, &mut session.state)?;
        Ok(session)
    }

    /// Current retained messages, including accepted quiet inputs. Empty on a fresh session.
    pub async fn history(&self) -> Result<Vec<Arc<crate::Message>>, Error> {
        Ok(self.access()?.history().to_vec())
    }

    /// Read the conversation identifier selected on attachment.
    pub async fn conversation_id(&self) -> Result<Option<String>, Error> {
        Ok(self.access()?.conversation_id().map(str::to_owned))
    }

    /// Capture the current session for restore. A running session cannot be captured.
    pub async fn snapshot(&self) -> Result<crate::SessionSnapshot, Error> {
        self.access()?.snapshot()
    }

    /// Compact under the supplied bound. A disabled policy returns no summary.
    pub async fn compact(&self, timeout: Duration) -> Result<Option<crate::Compacted>, Error> {
        self.access()?.compact(timeout).await
    }

    /// Reset the conversation while retaining the member configuration.
    pub async fn reset(&self) -> Result<(), Error> {
        self.access()?.reset().await
    }
}

/// One invocation. Polling consumes one event at a time. No task is spawned for this stream.
pub struct AgentTeamRun {
    start: Option<(Owner, Start)>,
    events: mpsc::Receiver<Event>,
    running: Option<Pending>,
    result: Option<Result<Response, Error>>,
}

impl AgentTeamRun {
    fn edit(mut self, edit: Configure) -> Result<Self, Error> {
        let (_, start) = self
            .start
            .as_mut()
            .ok_or_else(|| Error::config("cannot change an active run"))?;
        start.edits.push(edit);
        Ok(self)
    }

    /// Select the provider and model for this run. Defaults to the session's selection.
    pub fn with_model(self, provider: impl Into<String>, model: impl Into<String>) -> Result<Self, Error> {
        let pair = (provider.into(), model.into());
        self.edit(Box::new(move |r| r.with_model(pair.0, pair.1)))
    }

    /// Override the session's output budget. Validation occurs on the first poll.
    pub fn with_max_tokens(self, tokens: u32) -> Result<Self, Error> {
        self.edit(Box::new(move |r| r.with_max_tokens(tokens)))
    }

    /// Override the output format for one run. Inherits the agent format by default.
    pub fn with_output_format(self, format: crate::OutputFormat) -> Result<Self, Error> {
        self.edit(Box::new(move |r| r.with_output_format(format)))
    }

    /// Request a named JSON Schema with a synchronous parser. By default only model text is returned.
    pub fn with_structured_output<
        I: agent::DeserializeOwned + 'static,
        T: agent::Serialize + agent::DeserializeOwned + PartialEq + Send + Sync + 'static,
    >(
        self,
        name: impl Into<String>,
        schema: crate::RuntimeSchema<I, T>,
    ) -> Result<Self, Error> {
        let name = name.into();
        self.edit(Box::new(move |run| run.with_structured_output(name, schema)))
    }

    /// Override the agent's image policy. Defaults to projection for a text-only model.
    pub fn with_image_policy(self, policy: crate::InputPolicy) -> Result<Self, Error> {
        self.edit(Box::new(move |r| r.with_image_policy(policy)))
    }

    /// Override the agent's document policy. Defaults to projection for a text-only model.
    pub fn with_document_policy(self, policy: crate::InputPolicy) -> Result<Self, Error> {
        self.edit(Box::new(move |r| r.with_document_policy(policy)))
    }

    /// Cancel this invocation independently of team disposal. No additional signal by default.
    pub fn with_cancel(self, signal: Cancel) -> Result<Self, Error> {
        self.edit(Box::new(move |r| Ok(r.with_cancel(signal))))
    }

    /// Pull the next event. A terminal error is returned once and retained by [Self::finish].
    pub async fn next(&mut self) -> Option<Result<Event, Error>> {
        if let Some((owner, start)) = self.start.take() {
            self.running = Some(owner.start(start));
        }
        let running = self.running.as_mut()?;
        let reply = tokio::select! {
            biased;
            Some(event)=self.events.recv()=>return Some(Ok(event)),
            reply=running=>reply,
        };
        self.running = None;
        let failure = reply.as_ref().err().cloned();
        self.result = Some(reply);
        failure.map(Err)
    }

    /// Consume any remaining events and return the final response.
    pub async fn finish(mut self) -> Result<Response, Error> {
        while self.next().await.is_some() {}
        self.result.take().ok_or_else(|| Error::host("missing team response"))?
    }
}

enum Owner {
    Team(AgentTeamSession),
    Runtime(Box<Session>),
}

impl Owner {
    fn start(self, start: Start) -> Pending {
        match self {
            Self::Team(port) => Box::pin(async move { port.team.0.shared.turn(port.slot, Some(start)).await }),
            Self::Runtime(mut session) => Box::pin(async move {
                let reply = start.once(&mut session).await;
                let closed = session.close().await;
                let reply = reply?;
                closed?;
                Ok(reply)
            }),
        }
    }
}

impl Start {
    async fn once(self, session: &mut Session) -> Result<Response, Error> {
        let mut run = session.stream(self.input);
        for edit in self.edits {
            run = edit(run)?;
        }
        let Some(output) = self.output else {
            return run.finish().await;
        };
        loop {
            let permit = output.reserve().await.map_err(|_| Error::host("stream closed"))?;
            let Some(event) = run.next().await else {
                return run.finish().await;
            };
            permit.send(event?);
        }
    }
}

impl AgentTeamRun {
    pub(in crate::agent) fn one_shot(session: Session, input: UserInput) -> Self {
        Self::reader(Owner::Runtime(Box::new(session)), input)
    }

    fn reader(port: Owner, input: UserInput) -> Self {
        let (tx, rx) = mpsc::channel(1);
        let mut start = Start::new(input);
        start.output = Some(tx);
        Self {
            start: Some((port, start)),
            events: rx,
            running: None,
            result: None,
        }
    }

    /// Append invocation instructions after the base prompt. Nothing is appended by default.
    pub fn with_additional_instructions(self, text: impl Into<String>) -> Result<Self, Error> {
        let text = text.into();
        self.edit(Box::new(move |run| run.with_additional_instructions(text)))
    }
}

pub(super) struct Invocation<'a> {
    shared: &'a Shared,
    slot: u32,
    activity: resident::Activity,
    observer: Option<RunListener>,
    terminal: Option<RunDelivery>,
}

impl<'a> Invocation<'a> {
    pub(super) fn new(shared: &'a Shared, slot: u32, activity: resident::Activity) -> Self {
        let observer = activity.observer.receiver(shared.observer.clone(), None, None);
        Self {
            shared,
            slot,
            activity,
            observer,
            terminal: None,
        }
    }

    pub(super) async fn run(
        &mut self,
        session: &mut Session,
        input: Option<Start>,
        inbox: watch::Receiver<()>,
    ) -> Result<Response, Error> {
        self.shared.state().core.deliver(self.slot, &mut session.state)?;
        let start = input.unwrap_or_else(|| Start::new(UserInput::Pending));
        if let Some(control) = &self.shared.control {
            control.prepare(session)?;
            control.drain(&mut session.state, &session.resources);
        }
        let events = start.output.is_some() || self.observer.is_some();
        let mut run = Run::new(session, start.input, events).with_cancel(self.activity.stop.clone());
        for edit in start.edits {
            run = edit(run)?;
        }
        let mut listener = self.shared.control.as_ref().map(|_| {
            let listener = super::port::InvocationSignal::new(run.cancellation_reason());
            self.shared
                .observe_invocation(&self.activity.member, listener.signal.clone());
            listener
        });
        let limit = self.activity.deadline;
        let shared = self.shared;
        let result = tokio::select! {
            biased;
            reason=self.shared.stop.cancelled()=>Err(Error::Cancelled{reason:reason.to_owned()}),
            ()=shared.timer(limit)=>Err(Error::Cancelled{reason:"team operation timeout".into()}),
            reply=self.read(run,start.output,inbox)=>reply,
        };
        if let Some(observer) = listener.take() {
            observer.complete(&result);
        }
        result
    }

    async fn read(
        &mut self,
        mut run: Run<'_>,
        out: Option<mpsc::Sender<Event>>,
        mut inbox: watch::Receiver<()>,
    ) -> Result<Response, Error> {
        loop {
            let permit = match &out {
                Some(tx) => Some(tx.reserve().await.map_err(|_| Error::host("stream closed"))?),
                None => None,
            };
            let event = tokio::select! {
                biased;
                _=inbox.changed()=>{
                    run.deliver(|state,host|{
                        if let Some(control)=&self.shared.control{control.drain(state,host);}
                        self.shared.state().core.deliver(self.slot,state)
                    })?;
                    continue;
                },
                event=run.next()=>event,
            };
            let Some(event) = event else {
                return run.finish().await;
            };
            let event = event?;
            if let Some(permit) = permit {
                permit.send(event);
            } else if let Some(observer) = &self.observer {
                let terminal = self.activity.after_settlement(&event);
                let batch = observer.batch(&self.activity.member, vec![event]);
                self.observe(terminal, batch).await;
            }
        }
    }
    async fn observe(&mut self, terminal: bool, batch: Option<RunDelivery>) {
        if terminal {
            self.terminal = batch;
        } else if let Some(batch) = batch {
            batch.perform().await;
        }
    }

    pub(super) fn defer(&mut self) -> Option<RunDelivery> {
        self.terminal.take()
    }

    pub(super) async fn terminal(&mut self) {
        if let Some(batch) = self.terminal.take() {
            batch.perform().await;
        }
    }
}
