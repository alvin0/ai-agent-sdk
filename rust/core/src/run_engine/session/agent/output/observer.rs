//! The timeout belongs to one delivery. Each subsequent event gets a new window.
use super::{Error, Event};
use std::time::Duration;

impl Event {
    /// Default window in milliseconds for one session callback.
    pub const DEFAULT_OBSERVER_MS: u32 = 30_000;

    /// Validate an optional observer bound. A session uses 30 seconds by default.
    pub fn observer_timeout(value: Option<Duration>) -> Result<Duration, Error> {
        let timeout = value.unwrap_or_else(|| Duration::from_millis(u64::from(Self::DEFAULT_OBSERVER_MS)));
        let ms = u32::try_from(timeout.as_millis()).map_err(|_| Error::config(crate::leaf::TIMEOUT_ERROR))?;
        if !timeout.subsec_nanos().is_multiple_of(1_000_000) || !crate::leaf::valid_timeout(f64::from(ms), false) {
            return Err(Error::config(crate::leaf::TIMEOUT_ERROR));
        }
        Ok(timeout)
    }
}
