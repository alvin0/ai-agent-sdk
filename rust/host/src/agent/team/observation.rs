//! A slow reader may lag, but can never stall a team or grow its queue.
use super::{Driver, Error, Team, TeamSnapshot, TeamTimelineEvent};
use std::sync::Arc;
use tokio::sync::broadcast;

pub(super) type Events = broadcast::Sender<Arc<TeamTimelineEvent>>;
/// A bounded timeline reader. It does not keep the team alive.
pub type TeamSubscription = broadcast::Receiver<Arc<TeamTimelineEvent>>;

impl Team {
    /// Subscribe to subsequent timeline events. The last 256 events are buffered.
    /// A lagging reader gets [broadcast::error::RecvError::Lagged] and can recover with [Self::snapshot].
    /// The stream closes on team close or drop. No timeline is buffered before the first subscription.
    pub async fn subscribe(&self) -> Result<TeamSubscription, Error> {
        let mut driver = self.inner.lock().await;
        driver.check()?;
        driver.core.observe(true);
        Ok(driver
            .events
            .get_or_insert_with(|| broadcast::channel(256).0)
            .subscribe())
    }

    /// Capture the current member states and cumulative bills, even without a subscription.
    pub async fn snapshot(&self) -> Result<TeamSnapshot, Error> {
        let driver = self.inner.lock().await;
        driver.core.snapshot(driver.now())
    }
}

impl Driver {
    pub(super) fn publish(&mut self) {
        self.wake_timers();
        if self.events.as_ref().is_some_and(|events| events.receiver_count() == 0) {
            self.events = None;
            if self.listeners.event.is_none() {
                self.core.observe(false);
            }
        }
        for event in self.core.take_events() {
            self.listeners.emit(&event);
            if let super::AgentTeamEvent::Timeline(row) = event
                && let Some(events) = &self.events
            {
                let _ = events.send(row);
            }
        }
    }
}

impl Team {
    /// Wake an idle lead with unanswered input. The default reason is Host.
    /// Returns no reply if the lead was already busy or had nothing to read.
    pub async fn wake(&self) -> Result<Option<super::Response>, Error> {
        self.wake_for(super::TeamWakeReason::Host).await
    }

    /// Consume the lead inbox without injecting an additional prompt.
    pub async fn wake_for(&self, reason: super::TeamWakeReason) -> Result<Option<super::Response>, Error> {
        let lead = {
            let mut driver = self.inner.lock().await;
            driver.check()?;
            let now = driver.now();
            if !driver.core.request_lead_wake(reason, now)? {
                driver.publish();
                return Ok(None);
            }
            let member = super::Member::lead();
            let batch = driver.start(member, None, Some(super::Cancel::new()))?;
            let handle = driver.handle(member, String::new());
            driver.drive(batch).await?;
            handle
        };
        lead.result().await.map(Some)
    }
}
