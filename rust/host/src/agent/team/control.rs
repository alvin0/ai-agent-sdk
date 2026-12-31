//! Drive the lead continuation without holding the coordinator lock across waits.
use super::{AgentMemberOutcome, AgentTeamMemberStatus, Cancel, Error, Member, Team, resident};

impl Team {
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

    /// Wait for admitted work, member observers and any remaining lead synthesis.
    /// Concurrent callers join the same work. Dropping a wait leaves the team running.
    pub async fn when_quiet(&self) -> Result<(), Error> {
        loop {
            let mut driver = self.inner.lock().await;
            driver.check()?;
            if let Some(mut pending) = driver.listeners.observer_pending() {
                drop(driver);
                let _ = pending.changed().await;
                continue;
            }
            let busy = driver.quiet_pending();
            let now = driver.now();
            let next = driver.core.when_quiet(busy, now);
            driver.publish();
            driver.progress()?;
            match next? {
                resident::Quiet::Wait => {
                    let mut changed = driver.join_notification();
                    drop(driver);
                    let _ = changed.changed().await;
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
        let mut driver = self.inner.lock().await;
        driver.check()?;
        let now = driver.now();
        driver.core.record_outcome(name, outcome, now)?;
        driver.publish();
        driver.signal_join();
        Ok(())
    }
}
