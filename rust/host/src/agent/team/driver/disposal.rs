//! One shared close result. Waiting for a transport never holds the team lock.
use super::super::{Member, Team, TeamError};
use super::{
    Driver,
    resident::{self, CleanupDeadline, MemberCancellation, TeamClose, TeamStep},
};
use crate::{Cancel, Error};
use tokio::{
    sync::watch,
    task::JoinHandle,
    time::{Instant, sleep_until},
};

type ResultPort = watch::Receiver<Option<Result<(), Error>>>;

pub(super) struct Closing {
    result: ResultPort,
    task: Option<JoinHandle<()>>,
}

impl Drop for Closing {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

async fn drained(pending: Vec<(String, Cancel)>, limit: CleanupDeadline, at: Instant) -> Result<(), Error> {
    let elapsed = sleep_until(at + limit.duration());
    limit.drain(pending, elapsed).await
}

impl Team {
    /// Cancel message work without retiring the member. A worker's original assignment is left running.
    /// Unresponsive linked sends fail cancellation after the disposal limit (30 seconds by default).
    pub async fn cancel_member(&self, name: &str) -> Result<(), Error> {
        self.cancel_member_with_reason(name, resident::Team::cancellation_reason())
            .await
    }

    /// As [Self::cancel_member], with an explicit reason delivered to the member's cancellation signal.
    pub async fn cancel_member_with_reason(&self, name: &str, reason: &str) -> Result<(), Error> {
        let (pending, limit) = {
            let mut driver = self.inner.lock().await;
            driver.check()?;
            match driver.core.cancellation(name)? {
                MemberCancellation::Idle => return Ok(()),
                MemberCancellation::Local(member) => {
                    return driver.cancel_local(member, reason).await;
                }
                MemberCancellation::Linked(link, limit) => (driver.signal_links(Some(link), reason)?, limit),
            }
        };
        drained(pending, limit, Instant::now()).await
    }

    /// Stop admission, cancel active work and await cleanup. Repeated calls return the first disposal result.
    /// A timed-out link is forcibly detached before the error is returned. See [Error::unresponsive_members].
    pub async fn close(&self) -> Result<(), Error> {
        let mut port = {
            let mut driver = self.inner.lock().await;
            let plan = driver.core.shutdown_plan(driver.workers.enabled());
            if !driver.closed && plan.immediate(driver.links.pending(), !driver.active.is_empty()) {
                driver.begin_disposal()?;
                let outcome = driver.finish_disposal().await.map(drop);
                let (_, result) = watch::channel(Some(outcome.clone()));
                driver.closing = Some(Closing { result, task: None });
                return outcome;
            }
            driver.start_disposal(plan)?
        };
        let status = port
            .wait_for(Option::is_some)
            .await
            .map_err(|_| Error::Team(TeamError::Closed))?;
        status.clone().ok_or(Error::Team(TeamError::Closed))?
    }
}

impl Driver {
    pub(super) async fn cancel_local(&mut self, member: Member, reason: &str) -> Result<(), Error> {
        if self.active.contains_key(&member) {
            let batch = self.interrupt(member, reason.to_owned()).await?;
            self.drive(batch).await?;
        }
        Ok(())
    }

    fn begin_disposal(&mut self) -> Result<(), Error> {
        self.core.begin_dispose(self.now())?;
        self.resume_progress(resident::ProgressReceipt::Stop(
            resident::TeamProgressStopReason::Closed,
        ))?;
        self.closed = true;
        self.signal_join();
        self.workers.stop();
        if let Some(queue) = &self.stores {
            queue.stop();
        }
        self.board.close();
        self.listeners.begin_close();
        Ok(())
    }

    fn signal_local(&self, lead: bool) {
        for (member, run) in &self.active {
            if (*member == Member::lead()) == lead {
                run.signals.local.cancel("team closed");
            }
        }
    }
    fn start_disposal(&mut self, plan: TeamClose) -> Result<ResultPort, Error> {
        if let Some(closing) = &self.closing {
            return Ok(closing.result.clone());
        }
        self.begin_disposal()?;
        let at = Instant::now();
        let limit = self.core.disposal_deadline();
        let mut pending = Vec::new();
        for step in plan.steps() {
            match step {
                TeamStep::Lead => self.signal_local(true),
                TeamStep::Transport => pending = self.signal_links(None, "team closed")?,
                TeamStep::Workers { .. } => self.signal_local(false),
            }
        }
        let (tx, rx) = watch::channel(None);
        let owner = self.owner.clone();
        let task = tokio::spawn(async move {
            let transport = drained(pending, limit, at).await;
            if let Some(team) = owner.upgrade() {
                let members = Self::dispose_members(&team).await;
                tx.send_replace(Some(resident::Team::disposal_result(transport, members)));
            }
        });
        self.closing = Some(Closing {
            task: Some(task),
            result: rx.clone(),
        });
        Ok(rx)
    }

    async fn dispose_members(team: &tokio::sync::Mutex<Self>) -> Result<(), Error> {
        let endings = team.lock().await.finish_disposal().await?;
        let mut calls = tokio::task::JoinSet::new();
        for end in endings {
            calls.spawn(end.run());
        }
        while calls.join_next().await.is_some() {}
        Ok(())
    }

    async fn interrupt_group(&mut self) -> Result<(), Error> {
        for member in self.active.keys().copied().collect::<Vec<_>>() {
            if self.active.contains_key(&member) {
                let batch = self.interrupt(member, TeamError::Closed.to_string()).await?;
                self.drive(batch).await?;
            }
        }
        Ok(())
    }

    async fn finish_disposal(&mut self) -> Result<Vec<super::transfer::End>, Error> {
        self.close_links().await;
        let mut endings = Vec::new();
        for phase in crate::core::team::coordination::control::GroupStep::sequence() {
            use crate::core::team::coordination::control::GroupStep;
            match phase {
                GroupStep::Cancel => self.interrupt_group().await?,
                GroupStep::End => endings = self.take_endings()?,
            }
        }
        self.inboxes.clear();
        self.workers.drain().await;
        self.listeners.drain().await;
        self.core.finish_dispose(self.now())?;
        self.results.retain(|member, _| self.core.retains(*member));
        self.publish();
        self.events = None;
        if self.listeners.event.is_some() {
            let view = self.core.snapshot(self.now())?;
            self.listeners
                .emit(&super::super::AgentTeamEvent::TeamDisposed(view.team_id));
        }
        self.listeners = Default::default();
        Ok(endings)
    }
}

impl Driver {
    pub(super) async fn stopped(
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
        run.work
            .stop_model(run.signals.reason().unwrap_or("worker stopped"))
            .await;
        Ok(run.work.stopped())
    }
}
