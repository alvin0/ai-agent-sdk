//! Tokio executes the published effects. Only the core assigns worker slots,
//! admits mail, orders wakeups or releases a generation to its waiters.
mod dispatch;
mod disposal;
mod transfer;
use super::{
    Cancel, Error, Member, Resources, Signals, Work, Worker, needs_template,
    resident::{self, Batch, Dispatch},
    result::State,
    task::{self, Activity, Invocation, Notice, Ready, Receipt},
};
use crate::core::run_engine::agent::{Definition, RunInput};
use disposal::Closing;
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
    pub(super) overrides: Option<Arc<super::super::Tools>>,
    pub(super) host: Arc<Resources>,
    pub(super) definition: Arc<Definition>,
}

pub(super) struct Driver {
    pub(super) core: resident::Team,
    pub(super) lead: Port,
    pub(super) links: super::links::Links,
    pub(super) worker: Port,
    pub(super) workers: super::factory::Workers,
    sender: task::Mail,
    active: BTreeMap<Member, Activity>,
    inboxes: BTreeMap<Member, super::super::lifecycle::Inbox>,
    quiet: Option<watch::Sender<()>>,
    results: BTreeMap<Member, watch::Sender<State>>,
    pub(super) closed: bool,
    closing: Option<Closing>,
    pub(super) board: Arc<super::board::Queue>,
    pub(super) stores: Option<Arc<super::store::Queue>>,
    pub(super) owner: Weak<Mutex<Driver>>,
    pub(super) listeners: super::progress::Listeners,
    pub(super) address: String,
    caller: Option<Cancel>,
    pub(super) events: Option<super::observation::Events>,
}

impl Driver {
    pub(super) fn open(
        mut core: resident::Team,
        lead: Port,
        (worker, callbacks): (Port, super::factory::Callbacks),
        (address, listeners, stores): (String, super::progress::Listeners, Option<Arc<super::store::Queue>>),
    ) -> Result<Arc<Mutex<Self>>, Error> {
        let runtime = tokio::runtime::Handle::try_current().map_err(|err| Error::config(err.to_string()))?;
        let (sender, rx) = mpsc::unbounded_channel();
        if listeners.event.is_some() {
            core.observe_team();
            for event in core.take_events() {
                listeners.emit(&event);
            }
        }
        let team = Arc::new_cyclic(|owner| {
            Mutex::new(Self {
                core,
                lead,
                links: Default::default(),
                worker,
                workers: super::factory::Workers::new(callbacks),
                sender,
                active: BTreeMap::new(),
                inboxes: BTreeMap::new(),
                quiet: None,
                results: BTreeMap::new(),
                closed: false,
                closing: None,
                board: Arc::default(),
                stores,
                address,
                caller: None,
                listeners,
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
            if driver.closed {
                continue;
            }
            let member = notice.member;
            if let Err(error) = driver.advance(notice).await {
                driver.fail(member, error);
            }
        }
    }

    pub(super) fn port(&self, member: Member) -> &Port {
        if member == Member::lead() {
            &self.lead
        } else {
            self.workers.port(member).unwrap_or(&self.worker)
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
        let conversation_id = self.core.conversation_id(member).map(str::to_owned);
        let sender = self.channel(member);
        Worker {
            conversation_id,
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
        let mut work = self.prepare_member(member)?;
        let host = &self.port(member).host;
        let mut permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let prompt = text.is_some();
        let observer = self.core.observer(member, prompt);
        let input = RunInput {
            input: text.unwrap_or_default().into(),
            run_id: host.identity::<16>()?,
            trace_id: host.identity::<16>()?,
            span_id: host.identity::<8>()?,
            turn_trace_id: host.identity::<16>()?,
            started: host.clock.now(),
            stream: self.listeners.notify(observer).is_some(),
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
        if let Some(mut driver) = super::super::program::Driver::open(host, &mut work) {
            driver.run_id = Some(input.run_id.clone());
            if let Some(launches) = work.tools.programs.as_mut() {
                launches.resident = Some(driver);
            }
        }
        let definition = self.port(member).definition.clone();
        let (stream, expires) = self.begin_observer(member, observer)?;
        Self::deliver(&mut self.core, member, &work)?;
        let batch = self.core.start_member(member, input, (prompt, &definition))?;
        if member == Member::lead() {
            self.caller = signals.parent.clone();
        }
        self.channel(member).send_replace(State::default());
        self.active.insert(
            member,
            Activity {
                observer,
                stream,
                draining: None,
                signals: Arc::new(signals),
                expires,
                permit,
                pending: None,
                work,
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
        if result.as_ref().is_ok_and(Receipt::projects_hooks) {
            Self::deliver(&mut self.core, member, &run.work)?;
        }
        let batch = match result {
            Ok(Receipt::Child(input)) => return self.continue_program(member, *input),
            Ok(Receipt::Summarized) => {
                let (_, receipt) = run.work.finish_summary(self.core.maintenance(member)?, now)?;
                let Some(receipt) = receipt else {
                    self.continue_summary(member)?;
                    return Ok(());
                };
                self.core.resume(member, receipt)?
            }
            Ok(Receipt::Performed(receipts)) => self.core.resume(member, receipts)?,
            Ok(Receipt::Observed) => self.finish_observer(member)?,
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
                delivered: None,
            },
            true,
        );
    }

    fn complete(&mut self, member: Member, mut state: State, settled: bool) {
        self.signal_join();
        if let Some(run) = self.active.remove(&member) {
            run.settle(&state, &self.port(member).host);
        }
        if settled && member == Member::lead() {
            self.caller = None;
            if let Some(answer) = self.core.take_lead_answer() {
                state.result = Some(answer);
            }
        }
        if settled && let Some(sender) = self.results.get(&member) {
            sender.send_replace(state);
        }
    }

    pub(super) fn signal_join(&self) {
        if let Some(notice) = &self.quiet {
            notice.send_replace(());
        }
    }

    pub(super) fn work(&self, member: Option<Member>) -> crate::core::team::coordination::leases::Work {
        crate::core::team::coordination::leases::Work {
            running: member.map_or_else(|| !self.active.is_empty(), |id| self.active.contains_key(&id)),
            preparing: member.map_or_else(|| self.workers.preparing_any(), |id| self.workers.held(id)),
            delivering: member.is_none() && self.links.pending(),
        }
    }

    pub(super) fn join_notification(&mut self) -> watch::Receiver<()> {
        self.quiet.get_or_insert_with(|| watch::channel(()).0).subscribe()
    }

    pub(super) async fn drive(&mut self, batch: Batch) -> Result<(), Error> {
        let mut waves = VecDeque::from([batch]);
        while let Some(batch) = waves.pop_front() {
            self.publish();
            self.progress()?;
            for reply in batch.dispatches {
                self.dispatch(reply, &mut waves)?;
            }
            for removed in batch.removed {
                self.workers.retire(removed);
                self.inboxes.remove(&removed.session());
                self.active.retain(|id, _| !id.same_session(removed));
                self.results.retain(|id, _| !id.same_session(removed));
            }
            for cancellation in batch.cancellations {
                self.stop_workers(&cancellation.targets, &mut waves).await?;
                waves.push_back(self.core.acknowledge(cancellation, self.now())?);
            }
            self.start_ready(batch.ready, &mut waves)?;
        }
        Ok(())
    }

    fn start_ready(&mut self, ready: Vec<Member>, waves: &mut VecDeque<Batch>) -> Result<(), Error> {
        for member in ready {
            if !self.preparing(member)? {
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
            let deadline = self.core.worker_deadline();
            let limit = tokio::time::sleep(deadline.duration());
            if let Some(ready) = deadline.wait(task.stop(&run.signals.local), limit).await? {
                run.work = ready?;
            }
        }
        if let Some(summary) = run.work.summary.take() {
            return Ok(summary.stop(self.core.maintenance(member)?, "member stopped"));
        }
        Ok(run.work.stopped())
    }

    async fn interrupt(&mut self, member: Member, reason: String) -> Result<Batch, Error> {
        if let Some(run) = self.active.get_mut(&member)
            && run.observer.release_delivery(run.draining.is_some())
        {
            if let Some(task) = run.pending.take() {
                task.detach_delivery();
            }
            return self.finish_observer(member);
        }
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
}
