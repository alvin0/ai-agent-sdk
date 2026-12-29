use super::SseError;
use crate::io::{AbortSignal, Host, HostError};
use std::{
    future::{Future, poll_fn},
    task::Poll,
    time::Duration,
};

pub(super) struct IdleDeadline {
    timeout_ms: u64,
    activity_ms: Option<f64>,
    display_name: String,
}

impl IdleDeadline {
    pub(super) fn new(timeout_ms: u64, display_name: String) -> Self {
        Self {
            timeout_ms,
            activity_ms: None,
            display_name,
        }
    }

    pub(super) fn touch(&mut self, host: &impl Host) {
        self.activity_ms = Some(host.monotonic_ms());
    }

    pub(super) fn last_activity(&self) -> Option<f64> {
        self.activity_ms.filter(|time| time.is_finite())
    }

    pub(super) fn remaining(&mut self, host: &impl Host) -> Result<u64, SseError> {
        let now = host.monotonic_ms();
        let last = *self.activity_ms.get_or_insert(now);
        let remaining = self.timeout_ms as f64 - (now - last).max(0.0);
        if remaining <= 0.0 {
            return Err(self.error());
        }
        Ok(Duration::try_from_secs_f64(remaining.ceil() / 1000.0)
            .ok()
            .and_then(|duration| u64::try_from(duration.as_millis()).ok())
            .unwrap_or(self.timeout_ms))
    }

    pub(super) async fn read<T>(
        &self,
        read: impl Future<Output = Result<T, HostError>>,
        timer: impl Future<Output = Result<(), HostError>>,
        signal: &AbortSignal,
    ) -> Result<T, SseError> {
        match signal.race(read_or_timeout(read, timer)).await? {
            Some(value) => Ok(value),
            None => Err(self.error()),
        }
    }

    fn error(&self) -> SseError {
        SseError::new(
            "TIMEOUT",
            format!("{} stream idle for more than {}ms", self.display_name, self.timeout_ms),
        )
    }
}

// The losing read or timer is disposed when this future returns.
async fn read_or_timeout<T>(
    read: impl Future<Output = Result<T, HostError>>,
    timer: impl Future<Output = Result<(), HostError>>,
) -> Result<Option<T>, HostError> {
    let mut read = std::pin::pin!(read);
    let mut timer = std::pin::pin!(timer);
    poll_fn(|cx| {
        if let Poll::Ready(result) = timer.as_mut().poll(cx) {
            return Poll::Ready(result.map(|()| None));
        }
        read.as_mut().poll(cx).map(|result| result.map(Some))
    })
    .await
}
