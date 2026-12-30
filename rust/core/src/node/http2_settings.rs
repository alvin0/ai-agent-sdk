//! Portable time budgets for pooled HTTP/2 requests.
use std::time::Duration;

pub(super) const STREAMS: u32 = 100;
pub(super) const IDLE: u32 = 30_000;
pub(super) const CONNECT: u32 = 10_000;
pub(super) const FALLBACK: u32 = 300_000;
pub(super) const BODY: u32 = 300_000;
pub(super) const INVALID: &str = "HTTP/2 fetch limits must be positive numbers";

pub(super) fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// Per-pool connection and response budgets. All timeouts must be positive.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Http2Settings {
    /// Establish a connection within this time, ten seconds by default.
    pub connect_timeout: Duration,
    /// Keep an idle connection for up to thirty seconds by default.
    pub idle_timeout: Duration,
    /// Maximum wait for response data. Defaults to five minutes.
    pub body_timeout: Duration,
    /// Require HTTP/2 without HTTP/1.1 fallback. Off by default.
    pub require_http2: bool,
}

impl Default for Http2Settings {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_millis(u64::from(CONNECT)),
            idle_timeout: Duration::from_millis(u64::from(IDLE)),
            body_timeout: Duration::from_millis(u64::from(BODY)),
            require_http2: false,
        }
    }
}

impl Http2Settings {
    /// Use prior knowledge for an HTTP/2-only origin, including a cleartext loopback peer.
    pub fn prior_knowledge(mut self) -> Self {
        self.require_http2 = true;
        self
    }

    /// Validate configured timeouts before opening a connection.
    pub fn validate(self) -> Result<(), &'static str> {
        if [self.connect_timeout, self.idle_timeout, self.body_timeout]
            .into_iter()
            .all(|delay| positive(delay.as_secs_f64()))
        {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}
