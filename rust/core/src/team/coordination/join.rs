//! Outcome retained across lead mailbox deliveries and the cancellation scope of one join.

/// The last available answer. Suppressing an automatic wake ends synthesis without replacing it.
pub(crate) struct Answer<T> {
    latest: Option<T>,
    stopped: bool,
}

impl<T> Default for Answer<T> {
    fn default() -> Self {
        Self {
            latest: None,
            stopped: false,
        }
    }
}

impl<T> Answer<T> {
    /// An interim answer may be absent while a run still owns the lead.
    pub(crate) fn record(&mut self, wake: bool, value: Option<T>) {
        self.stopped = wake && value.is_none();
        if value.is_some() {
            self.latest = value;
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped
    }

    pub(crate) fn pending(&self) -> bool {
        self.latest.is_none()
    }

    pub(crate) fn take(&mut self) -> Option<T> {
        std::mem::take(self).latest
    }
}

/// Only the invocation that owns a group may cancel it after a failure.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Cause {
    /// The members had their time. The lead goes on without them.
    Timeout,
    /// The run of the lead failed.
    Failure,
    /// The caller stopped the run.
    Abort,
}

impl Cause {
    pub(crate) fn conclude(owns: bool, failed: bool, aborted: bool) -> Option<Self> {
        (owns && failed).then_some(if aborted { Self::Abort } else { Self::Failure })
    }
}
