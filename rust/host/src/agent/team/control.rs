//! Drive the lead continuation without holding the coordinator lock across waits.
use super::{AgentMemberOutcome, AgentTeamMemberStatus, Cancel, Error, Member, Team, resident};

use crate::agent::team::WaitReservation;
impl Team {
    /// Read the lead's currently disclosed team controls, in model order. Empty once disposal starts.
    pub async fn control_catalog(&self) -> Vec<crate::ToolSchema> {
        let driver = self.inner.lock().await;
        driver.core.control_catalog(driver.closed)
    }

    /// Reserve the caller's wait on all targets until the returned guard is dropped.
    /// Repeated reservations are independent. A cycle fails with `TEAM_WAIT_CYCLE`.
    /// This does not suspend the caller or start work on any member.
    pub async fn begin_wait(
        &self,
        sender: &str,
        targets: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<WaitReservation, Error> {
        let targets = targets.into_iter().map(Into::into).collect::<Vec<_>>();
        let driver = self.inner.lock().await;
        driver.check()?;
        driver.core.begin_wait(sender, &targets)
    }

    /// Add a user instruction, interrupt a pending lead wait, and schedule any necessary wake.
    /// Returns true on acceptance. Does not wait for the lead to finish.
    pub async fn steer(&self, text: impl Into<String>) -> Result<bool, Error> {
        let text = text.into();
        self.open_stores(None).await?;
        let mut owner = self.inner.lock().await;
        owner.check()?;
        let now = owner.now();
        let (accepted, batch) = owner.core.steer(text, now)?;
        owner.drive(batch).await?;
        Ok(accepted)
    }

    /// Wait until one local or linked member is idle, without asking the lead for synthesis.
    /// Dropping this wait leaves work running. A later wake is checked again before returning.
    pub async fn when_idle(&self, name: &str) -> Result<(), Error> {
        loop {
            let mut driver = self.inner.lock().await;
            driver.check()?;
            if driver.core.idle(name, |id| driver.work(Some(id)))? {
                return Ok(());
            }
            let mut changed = driver.join_notification();
            drop(driver);
            let _ = changed.changed().await;
        }
    }

    /// Wait for admitted work, member observers and any remaining lead synthesis.
    /// Concurrent callers join the same work. Dropping a wait leaves the team running.
    pub async fn when_quiet(&self) -> Result<(), Error> {
        self.when_quiet_with_cancel(Cancel::new()).await
    }

    /// Wait for a quiet team until cancelled. This signal belongs only to the caller.
    /// The lead, workers and other waits continue even if this signal was already cancelled.
    pub async fn when_quiet_with_cancel(&self, cancel: Cancel) -> Result<(), Error> {
        use resident::Quiet;
        loop {
            let mut driver = Quiet::observe(&cancel, self.inner.lock()).await?;
            if !driver.closed
                && let Some(mut pending) = driver.listeners.observer_pending()
            {
                drop(driver);
                let _ = Quiet::observe(&cancel, pending.changed()).await?;
                continue;
            }
            let busy = driver.work(None);
            let now = driver.now();
            let closing = driver.closed;
            let next = driver.core.join_group(busy, closing, now);
            if !closing {
                driver.publish();
                driver.progress()?;
            }
            match next? {
                resident::Quiet::Closing => {
                    drop(driver);
                    return Quiet::observe(&cancel, self.close()).await?;
                }
                resident::Quiet::Wait => {
                    let mut changed = driver.join_notification();
                    drop(driver);
                    let _ = Quiet::observe(&cancel, changed.changed()).await?;
                }
                resident::Quiet::Wake => {
                    let batch = driver.start(Member::lead(), None, Some(Cancel::new()))?;
                    driver.drive(batch).await?;
                }
                resident::Quiet::Settled => return Ok(()),
            }
        }
    }

    /// Read the lead or worker's status without waiting for it to settle.
    pub async fn member_status(&self, name: &str) -> Result<AgentTeamMemberStatus, Error> {
        self.inner.lock().await.core.member_status(name)
    }

    /// Read the last known result without claiming it. Initially absent.
    pub async fn member_outcome(&self, name: &str) -> Result<Option<AgentMemberOutcome>, Error> {
        self.inner.lock().await.core.member_outcome(name)
    }

    /// Publish a caller-supplied settlement without additional usage.
    pub async fn record_outcome(&self, name: &str, outcome: AgentMemberOutcome) -> Result<(), Error> {
        self.record_outcome_with_usage(name, outcome, None).await
    }

    /// Supply the external run id and usage for this result. Each run is reported once.
    /// Omit the bill to use the most recent idle run, as in [Self::record_outcome].
    pub async fn record_outcome_with_usage(
        &self,
        name: &str,
        outcome: AgentMemberOutcome,
        usage: impl Into<Option<super::TeamSettlementUsage>>,
    ) -> Result<(), Error> {
        let usage = usage.into();
        let mut driver = self.inner.lock().await;
        driver.check()?;
        let now = driver.now();
        driver.core.record_outcome_with_usage(name, (outcome, usage), now)?;
        driver.publish();
        driver.signal_join();
        Ok(())
    }
}
