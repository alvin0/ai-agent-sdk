use super::delivery_retry_delay;
use crate::leaf::constants::{DRAIN_BACKGROUND_ATTEMPTS, DRAIN_BACKOFF_MAX_MS, DRAIN_BACKOFF_MIN_MS};

#[derive(Default)]
pub(crate) struct Pause {
    pub(crate) count: u32,
    pub(crate) until: f64,
}

impl Pause {
    pub(crate) fn fail(&mut self, now: f64) {
        self.count = self.count.saturating_add(1);
        let delay = delivery_retry_delay(self.count, DRAIN_BACKOFF_MIN_MS, DRAIN_BACKOFF_MAX_MS);
        self.until = now + f64::from(delay);
    }

    pub(crate) fn down(&self) -> bool {
        self.count >= DRAIN_BACKGROUND_ATTEMPTS
    }

    pub(crate) fn tentative(&self) -> bool {
        self.count < DRAIN_BACKGROUND_ATTEMPTS - 1
    }
}
