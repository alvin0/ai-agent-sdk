//! A caller can share a signal among runs. A local drop never cancels its siblings.
use crate::{Cancel, Error};
use std::{future::pending, time::Duration};
use tokio::time::{Instant, sleep_until};

#[derive(Default)]
pub(super) struct Signals {
    pub(super) parent: Option<Cancel>,
    pub(super) local: Cancel,
    deadline: Option<Instant>,
}

impl Signals {
    pub(super) fn start(&mut self, limit: Option<Duration>) -> Result<(), Error> {
        self.deadline = limit
            .map(|d| {
                Instant::now()
                    .checked_add(d)
                    .ok_or_else(|| Error::config("run timeout too large"))
            })
            .transpose()?;
        Ok(())
    }

    pub(super) fn reason(&self) -> Option<&str> {
        self.local.reason().or_else(|| self.parent.as_ref()?.reason())
    }

    pub(super) fn check(&self) -> Result<(), Error> {
        if let Some(reason) = self.reason() {
            return Err(Error::Cancelled {
                reason: reason.to_owned(),
            });
        }
        if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(Error::deadline());
        }
        Ok(())
    }

    pub(super) async fn interrupted(&self) -> Error {
        tokio::select! {
            biased;
            reason = self.local.cancelled() => Error::Cancelled { reason: reason.into() },
            reason = async {
                match &self.parent {
                    Some(token) => token.cancelled().await,
                    None => pending().await,
                }
            } => Error::Cancelled { reason:reason.into() },
            () = async {
                match self.deadline {
                    Some(at) => sleep_until(at).await,
                    None => pending().await,
                }
            } => Error::deadline(),
        }
    }
}
