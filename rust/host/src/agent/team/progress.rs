//! Real timer handles and application callbacks. All schedule changes, including
//! the response to a missed delivery, go through the resident coordinator.
use super::{
    AgentTeamEvent, Driver, Error, Team, TeamBuilder, TeamProgressHostStopReason, TeamProgressOptions,
    TeamProgressState,
    resident::{ProgressEffect, ProgressReceipt, TeamObserver, TeamProgressSchedule},
};
use crate::Event;
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    task::{JoinHandle, JoinSet},
};

type EventFn = Box<dyn Fn(&AgentTeamEvent) -> Result<(), Error> + Send + Sync>;
type Outcome = Pin<Box<dyn Future<Output = Result<(), Error>> + Send>>;
pub(super) type RunFn = Arc<dyn Fn(String, Event) -> Outcome + Send + Sync>;

#[derive(Default)]
pub(super) struct Listeners {
    pub(super) event: Option<EventFn>,
    agent: Option<RunFn>,
    worker: Option<RunFn>,
    session: Option<RunFn>,
    timeout: Option<Duration>,
    timer: Option<Timer>,
    mailbox: std::collections::BTreeMap<super::resident::WakeClock, WakeTask>,
    terminal: JoinSet<()>,
    last: Option<watch::Receiver<()>>,
}

struct WakeTask(JoinHandle<()>);
impl Drop for WakeTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Timer(TeamProgressSchedule, JoinHandle<()>);
impl Drop for Timer {
    fn drop(&mut self) {
        self.1.abort();
    }
}

impl TeamBuilder {
    /// Enable lead-requested progress with the supplied bounds. Disabled on a default team.
    pub fn progress_updates(mut self, limits: TeamProgressOptions) -> Self {
        self.options.progress_updates = true;
        self.options.progress_limits = limits;
        self
    }

    /// Register a synchronous observer. No observer is installed by default.
    /// An error counts against delivery only for periodic progress reports.
    pub fn on_event<F>(mut self, observer: F) -> Self
    where
        F: Fn(&AgentTeamEvent) -> Result<(), Error> + Send + Sync + 'static,
    {
        self.listeners.event = Some(Box::new(observer));
        self
    }

    /// Observe run events when the team wakes a member. Disabled by default.
    pub fn on_agent_event<F, Fut>(mut self, observer: F) -> Self
    where
        F: Fn(String, Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.listeners.agent = Some(Arc::new(move |member, event| Box::pin(observer(member, event))));
        self
    }

    /// Observe delegated worker runs in event order. Disabled by default.
    /// The model may start while callbacks run. Results become available to the
    /// lead after delivery, with a separate timeout for each event. An error
    /// or timeout leaves later events intact. Different workers can overlap.
    pub fn on_worker_event<F, Fut>(mut self, observer: F) -> Self
    where
        F: Fn(String, Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.listeners.worker = Some(Arc::new(move |member, event| Box::pin(observer(member, event))));
        self
    }

    /// Observe a worker session when no per-team worker observer is registered. Disabled by default.
    pub fn on_worker_session_event<F, Fut>(mut self, observer: F) -> Self
    where
        F: Fn(String, Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.listeners.session = Some(Arc::new(move |member, event| Box::pin(observer(member, event))));
        self
    }

    /// Bound each asynchronous observer call. The default is one second.
    pub fn observer_timeout(mut self, timeout: Duration) -> Self {
        self.listeners.timeout = Some(timeout);
        self
    }
}

impl Team {
    /// Read the active or most recently stopped progress state. No timer is started by reading.
    pub async fn progress_updates(&self) -> Result<TeamProgressState, Error> {
        let driver = self.inner.lock().await;
        driver.core.progress_updates(driver.now())
    }

    /// Stop progress with the default host reason.
    pub async fn stop_progress_updates(&self) -> Result<(), Error> {
        self.stop_progress_updates_for(TeamProgressHostStopReason::Host).await
    }

    /// Stop progress with an explicit host reason. Stopping twice does not publish twice.
    pub async fn stop_progress_updates_for(&self, reason: TeamProgressHostStopReason) -> Result<(), Error> {
        let mut driver = self.inner.lock().await;
        driver.resume_progress(ProgressReceipt::Stop(reason.into()))
    }
}

impl Driver {
    pub(super) fn resume_progress(&mut self, receipt: ProgressReceipt) -> Result<(), Error> {
        self.core.resume_progress(receipt, self.now())?;
        self.progress()
    }

    pub(super) fn wake_timers(&mut self) {
        for timer in self.core.take_wake_timers() {
            let clock = timer.clock;
            let Some(ms) = timer.after_ms else {
                self.listeners.mailbox.remove(&clock);
                continue;
            };
            self.arm_wake(clock, Duration::from_millis(u64::from(ms)));
        }
    }

    fn arm_wake(&mut self, clock: super::resident::WakeClock, delay: Duration) {
        let owner = self.owner.clone();
        let deadline = tokio::time::Instant::now() + delay;
        let handle = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(team) = owner.upgrade() {
                let mut driver = team.lock().await;
                let _ = driver.resume_deadline(clock).await;
                driver.listeners.mailbox.remove(&clock);
            }
        });
        self.listeners.mailbox.insert(clock, WakeTask(handle));
    }

    pub(super) fn progress(&mut self) -> Result<(), Error> {
        loop {
            let work = self.core.take_progress();
            if work.is_empty() {
                return Ok(());
            }
            for effect in work {
                self.apply_progress(effect)?;
            }
        }
    }

    fn arm(&mut self, schedule: TeamProgressSchedule, ticket: super::resident::TeamProgressTicket, delay: Duration) {
        let owner = self.owner.clone();
        let deadline = tokio::time::Instant::now() + delay;
        let handle = tokio::spawn(async move {
            tokio::time::sleep_until(deadline).await;
            if let Some(team) = owner.upgrade() {
                let _ = team.lock().await.resume_progress(ProgressReceipt::Timer(ticket));
            }
        });
        self.listeners.timer = Some(Timer(schedule, handle));
    }

    fn apply_progress(&mut self, effect: ProgressEffect) -> Result<(), Error> {
        match effect {
            ProgressEffect::Arm(schedule, ticket, delay) => self.arm(schedule, ticket, delay),
            ProgressEffect::Disarm(schedule, event) => {
                if self.listeners.timer.as_ref().is_some_and(|t| t.0 == schedule) {
                    self.listeners.timer = None;
                }
                if let Some(event) = event {
                    self.listeners.emit(&AgentTeamEvent::Progress(event));
                }
            }
            ProgressEffect::Deliver(ticket, event) => {
                let success = self.listeners.emit(&AgentTeamEvent::Progress(event));
                self.core
                    .resume_progress(ProgressReceipt::Delivered(ticket, success), self.now())?;
            }
        }
        Ok(())
    }
}

impl Listeners {
    pub(super) fn begin_close(&mut self) {
        self.mailbox.clear();
        if TeamObserver::Worker.detach_previous(true) {
            self.terminal.detach_all();
            self.last = None;
        }
    }

    pub(super) fn drain_worker(&mut self, stream: Sink, delivery: Option<RunDelivery>) {
        self.terminal.spawn(stream.finish(delivery));
    }

    pub(super) async fn drain(&mut self) {
        while self.terminal.join_next().await.is_some() {}
    }

    pub(super) fn emit(&self, event: &AgentTeamEvent) -> bool {
        self.event.as_ref().is_none_or(|handler| handler(event).is_ok())
    }

    pub(super) fn check(&self) -> Result<(), Error> {
        TeamObserver::timeout(self.timeout).map(drop)
    }

    pub(super) fn forwards_worker(&self, kind: TeamObserver) -> bool {
        kind == TeamObserver::Worker && self.worker.is_some()
    }

    pub(super) fn notify(&self, kind: TeamObserver) -> Option<RunListener> {
        let callback = kind.receiver(self.agent.as_ref(), self.worker.as_ref(), self.session.as_ref())?;
        Some(RunListener(callback.clone(), TeamObserver::timeout(self.timeout).ok()?))
    }

    pub(super) fn observer_pending(&self) -> Option<watch::Receiver<()>> {
        self.last
            .as_ref()
            .filter(|done| matches!(done.has_changed(), Ok(false)))
            .cloned()
    }

    pub(super) fn finish(&mut self, delivery: Option<RunDelivery>) -> Option<watch::Receiver<()>> {
        while self.terminal.try_join_next().is_some() {}
        if let Some(delivery) = delivery {
            let previous = self.last.take();
            let (tx, rx) = watch::channel(());
            self.terminal.spawn(async move {
                delivery.perform().await;
                wait(previous).await;
                drop(tx);
            });
            self.last = Some(rx);
        }
        self.last.clone()
    }
}

pub(super) async fn wait(delivery: Option<watch::Receiver<()>>) {
    if let Some(mut done) = delivery {
        let _ = done.changed().await;
    }
}

#[derive(Clone)]
pub(super) struct RunListener(RunFn, Duration);
pub(super) struct RunDelivery {
    listener: RunListener,
    name: String,
    events: Vec<Event>,
}

impl RunListener {
    pub(super) fn connect(handler: RunFn, timeout: Duration) -> Self {
        Self(handler, timeout)
    }

    pub(super) fn batch(&self, name: &str, events: Vec<Event>) -> Option<RunDelivery> {
        (!events.is_empty()).then(|| RunDelivery {
            listener: self.clone(),
            name: name.to_owned(),
            events,
        })
    }
}

impl RunDelivery {
    pub(super) async fn perform(self) {
        let RunListener(handler, timeout) = self.listener;
        for event in self.events {
            let _ = tokio::time::timeout(timeout, handler(self.name.clone(), event)).await;
        }
    }
}

/// A worker owns one ordered sink. A slow callback exerts backpressure on
/// a long stream without making the first model call depend on the first notice.
pub(super) struct Sink {
    sender: Option<tokio::sync::mpsc::Sender<RunDelivery>>,
    reader: JoinHandle<()>,
}

impl Sink {
    pub(super) fn start() -> Self {
        let (sender, mut input) = tokio::sync::mpsc::channel::<RunDelivery>(16);
        let reader = tokio::spawn(async move {
            while let Some(batch) = input.recv().await {
                batch.perform().await;
            }
        });
        Self {
            sender: Some(sender),
            reader,
        }
    }

    pub(super) fn port(&self) -> Option<tokio::sync::mpsc::Sender<RunDelivery>> {
        self.sender.clone()
    }

    pub(super) async fn finish(mut self, last: Option<RunDelivery>) {
        if let (Some(last), Some(sender)) = (last, self.sender.take()) {
            let _ = sender.send(last).await;
        }
        let _ = (&mut self.reader).await;
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        self.reader.abort();
    }
}
