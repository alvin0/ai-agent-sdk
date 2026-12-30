//! Tokio executes the published effects. Only the core assigns worker slots,
//! admits mail, orders wakeups or releases a generation to its waiters.
use super::{
    Cancel, Error, Member, Resources, Signals, Work, Worker, needs_template,
    resident::{self, Batch, Dispatch},
    result::State,
    task::{self, Activity, Invocation, Notice, Ready, Receipt},
};
use crate::core::run_engine::agent::{Definition, RunInput};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Weak},
};
use tokio::{
    sync::{Mutex, mpsc, watch},
    time::Instant,
};

#[derive(Clone)]
pub(super) struct Port {
    pub(super) host: Arc<Resources>,
    pub(super) definition: Arc<Definition>,
}

pub(super) struct Driver {
    pub(super) core: resident::Team,
    lead: Port,
    worker: Port,
    sender: task::Mail,
    active: BTreeMap<Member, Activity>,
    results: BTreeMap<Member, watch::Sender<State>>,
    pub(super) closed: bool,
    owner: Weak<Mutex<Driver>>,
    pub(super) address: String,
    caller: Option<Cancel>,
    pub(super) events: Option<super::observation::Events>,
}

impl Driver {
    pub(super) fn open(
        core: resident::Team,
        lead: Port,
        worker: Port,
        address: String,
    ) -> Result<Arc<Mutex<Self>>, Error> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|err| Error::config(err.to_string()))?;
        let (sender, rx) = mpsc::unbounded_channel();
        let team = Arc::new_cyclic(|owner| {
            Mutex::new(Self {
                core,
                lead,
                worker,
                sender,
                active: BTreeMap::new(),
                results: BTreeMap::new(),
                closed: false,
                address,
                caller: None,
                events: None,
                owner: owner.clone(),
            })
        });
        runtime.spawn(Self::listen(Arc::downgrade(&team), rx));
        Ok(team)
    }

    async fn listen(team: Weak<Mutex<Self>>, mut rx: mpsc::UnboundedReceiver<Notice>) {
        while let Some(notice) = rx.recv().await {
            let Some(owner) = team.upgrade() else { break };
            let mut driver = owner.lock().await;
            let member = notice.member;
            if let Err(error) = driver.advance(notice).await {
                driver.fail(member, error);
            }
        }
    }

    fn port(&self, member: Member) -> &Port {
        if member == Member::lead() {
            &self.lead
        } else {
            &self.worker
        }
    }

    pub(super) fn admit_worker(&self) -> Result<(), Error> {
        self.check()?;
        if let Some(owner) = &self.worker.host.owner {
            owner.check()?;
        }
        Ok(())
    }
    pub(super) fn now(&self) -> crate::core::run_engine::agent::Moment {
        self.lead.host.clock.now()
    }

    // Pending work belongs to a generation. Observers belong to the worker
    // throughout its life, even when the coordinator starts another generation.
    fn channel(&mut self, member: Member) -> &watch::Sender<State> {
        if !self.results.contains_key(&member)
            && let Some(old) = self.results.keys().find(|key| key.same_session(member)).copied()
            && let Some(pipe) = self.results.remove(&old)
        {
            self.results.insert(member, pipe);
        }
        self.results
            .entry(member)
            .or_insert_with(|| watch::channel(State::default()).0)
    }

    pub(super) fn handle(&mut self, member: Member, name: String) -> Worker {
        let sender = self.channel(member);
        Worker {
            member,
            name,
            rx: sender.subscribe(),
            team: self.owner.clone(),
        }
    }

    pub(super) fn start(
        &mut self,
        member: Member,
        text: Option<String>,
        parent: Option<Cancel>,
    ) -> Result<Batch, Error> {
        self.check()?;
        let host = &self.port(member).host;
        let mut permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let prompt = text.is_some();
        let input = RunInput {
            input: text.unwrap_or_default().into(),
            run_id: host.identity::<16>()?,
            trace_id: host.identity::<16>()?,
            span_id: host.identity::<8>()?,
            started: host.clock.now(),
            stream: false,
        };
        let mut signals = Signals::default();
        if member == Member::lead() {
            signals.parent = parent.or_else(|| self.caller.clone());
        }
        signals.start(host.requests.timeout())?;
        if let Some(permit) = &mut permit {
            signals.local = permit.signal();
            permit.start_run(&input);
        }
        let expires = self
            .core
            .worker_timeout(member)
            .map(|duration| Instant::now() + duration);
        let batch = if prompt {
            self.core.start(member, input)?
        } else {
            self.core.start_inbox(member, input)?
        };
        if member == Member::lead() {
            self.caller = signals.parent.clone();
        }
        self.channel(member).send_replace(State::default());
        self.active.insert(
            member,
            Activity {
                signals: Arc::new(signals),
                expires,
                permit,
                pending: None,
                work: Work::default(),
            },
        );
        Ok(batch)
    }

    async fn advance(&mut self, notice: Notice) -> Result<(), Error> {
        let member = notice.member;
        let now = self.now();
        let Some(run) = self.active.get_mut(&member) else {
            return Ok(());
        };
        if !run.pending.as_ref().is_some_and(|task| task.matches(&notice)) {
            return Ok(());
        }
        let pending = run.pending.take().ok_or_else(|| Error::host("missing pending work"))?;
        let Ready { work, result } = pending.take().await?;
        if let Some(permit) = &mut run.permit
            && let Ok(Receipt::Performed(replies)) = &result
        {
            permit.complete(replies);
        }
        run.work = work;
        let batch = match result {
            Ok(Receipt::Summarized) => {
                let (_, receipt) = run.work.finish_summary(self.core.maintenance(member)?, now)?;
                self.core.resume(member, receipt)?
            }
            Ok(Receipt::Performed(receipts)) => self.core.resume(member, receipts)?,
            Ok(Receipt::Timer(wait)) => self.core.tick(member, wait, now)?,
            Ok(Receipt::Expired) => {
                let stopped = self.stopped(member).await?;
                self.core.expire(member, now, stopped)?
            }
            Err(error) => {
                let mut batch = self.interrupt(member, error.to_string()).await?;
                super::result::fail_member(&mut batch, member, &error);
                batch
            }
        };
        self.drive(batch).await
    }

    fn fail(&mut self, member: Member, error: Error) {
        self.complete(
            member,
            State {
                result: Some(Err(error)),
                report: None,
            },
            true,
        );
    }

    fn complete(&mut self, member: Member, state: State, settled: bool) {
        if let Some(run) = self.active.remove(&member) {
            run.settle(&state, &self.port(member).host);
        }
        if settled && member == Member::lead() {
            self.caller = None;
        }
        if settled && let Some(sender) = self.results.get(&member) {
            sender.send_replace(state);
        }
    }

    fn dispatch(&mut self, reply: Dispatch, waves: &mut VecDeque<Batch>) -> Result<(), Error> {
        let Dispatch {
            member,
            packet,
            pause,
            tools,
            settled,
        } = reply;
        let packet = match packet {
            Err(error) => {
                self.fail(member, error);
                return Ok(());
            }
            Ok(packet) => packet,
        };
        if let Some(permit) = self.active.get_mut(&member).and_then(|run| run.permit.as_mut()) {
            permit.dispatch(&packet);
        }
        if let Some(end) = packet.end {
            self.complete(
                member,
                State {
                    result: Some(end.result),
                    report: Some(end.report),
                },
                settled,
            );
            return Ok(());
        }
        let port = self.port(member);
        let host = port.host.clone();
        let template = if tools.is_empty() && !packet.effects.iter().any(needs_template) {
            None
        } else {
            Some(self.core.template(member, &port.definition, tools)?)
        };
        let run = self
            .active
            .get_mut(&member)
            .ok_or_else(|| Error::host("inactive team member"))?;
        run.work.template = template;
        run.work.estimation.due = packet.estimate_usage;
        run.work.accept(packet.effects, packet.model_wait_ms);
        if let Some(id) = run.work.maintenance()
            && let (_, Some(receipts)) = run.work.prepare_summary(id, self.core.maintenance(member)?, &host)?
        {
            waves.push_back(self.core.resume(member, receipts)?);
            return Ok(());
        }
        let invocation = Invocation {
            work: std::mem::take(&mut run.work),
            signals: run.signals.clone(),
            expires: run.expires,
            pause,
        };
        run.pending = Some(invocation.launch(member, host, self.sender.clone()));
        Ok(())
    }

    pub(super) async fn drive(&mut self, batch: Batch) -> Result<(), Error> {
        let mut waves = VecDeque::from([batch]);
        while let Some(batch) = waves.pop_front() {
            self.publish();
            for reply in batch.dispatches {
                self.dispatch(reply, &mut waves)?;
            }
            for removed in batch.removed {
                self.active.retain(|id, _| !id.same_session(removed));
                self.results.retain(|id, _| !id.same_session(removed));
            }
            for cancellation in batch.cancellations {
                self.stop_workers(&cancellation.targets, &mut waves).await?;
                waves.push_back(self.core.acknowledge(cancellation, self.now())?);
            }
            for member in batch.ready {
                waves.push_back(self.start(member, None, None)?);
            }
        }
        Ok(())
    }

    async fn stop_workers(&mut self, targets: &[Member], waves: &mut VecDeque<Batch>) -> Result<(), Error> {
        for &member in targets {
            if self.active.contains_key(&member) {
                waves.push_back(self.interrupt(member, "worker stopped".into()).await?);
            }
        }
        Ok(())
    }

    async fn stopped(
        &mut self,
        member: Member,
    ) -> Result<(Option<crate::core::run_engine::agent::CallTiming>, bool), Error> {
        let run = self
            .active
            .get_mut(&member)
            .ok_or_else(|| Error::host("no active member"))?;
        if let Some(task) = run.pending.take() {
            run.work = task.stop(&run.signals.local).await?;
        }
        if let Some(summary) = run.work.summary.take() {
            return Ok(summary.stop(self.core.maintenance(member)?, "member stopped"));
        }
        Ok(run.work.stopped())
    }

    async fn interrupt(&mut self, member: Member, reason: String) -> Result<Batch, Error> {
        let state = self.stopped(member).await?;
        self.core.interrupt(member, (self.now(), reason), state)
    }

    pub(super) fn attached(&self, worker: &Worker) -> Result<Member, Error> {
        self.check()?;
        if !self.owner.ptr_eq(&worker.team) {
            return Err(Error::Team(super::TeamError::ForeignWorker));
        }
        let member = self
            .core
            .member(&worker.name)
            .filter(|id| id.same_session(worker.member))
            .ok_or(Error::Team(super::TeamError::Detached))?;
        if !self
            .results
            .get(&member)
            .is_some_and(|tx| tx.subscribe().same_channel(&worker.rx))
        {
            return Err(Error::Team(super::TeamError::Detached));
        }
        Ok(member)
    }

    pub(super) async fn close_worker(&mut self, worker: &Worker) -> Result<(), Error> {
        let member = self.attached(worker)?;
        self.core.begin_close(member)?;
        if self.active.contains_key(&member) {
            let batch = self.interrupt(member, "worker closed".into()).await?;
            self.drive(batch).await?;
        }
        let batch = self.core.close(member, self.now())?;
        self.drive(batch).await
    }

    pub(super) async fn close(&mut self) -> Result<(), Error> {
        if self.closed {
            return Ok(());
        }
        self.core.begin_dispose(self.now())?;
        self.closed = true;
        for member in self.active.keys().copied().collect::<Vec<_>>() {
            if self.active.contains_key(&member) {
                let batch = self.interrupt(member, super::TeamError::Closed.to_string()).await?;
                self.drive(batch).await?;
            }
        }
        self.results.clear();
        self.core.finish_dispose(self.now())?;
        self.publish();
        self.events = None;
        Ok(())
    }
}
