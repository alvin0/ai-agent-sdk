//! The in-flight stream and explicit close share one pending provider cleanup.
//! Dropping an unpolled stream does not start work or spawn a background task.
use super::{Cancel, Error, ModelStream, Retrying, Wait, policy, schedule};
use futures_util::future::{Either, select};
use std::{sync::Mutex, time::Duration};

pub(super) struct Teardown {
    pending: Mutex<Option<Wait>>,
    timeout: Duration,
    sleep: fn(Cancel, Duration) -> Wait,
    cancel: Cancel,
}

impl Teardown {
    pub(super) fn new(owner: &Retrying, cancel: Cancel) -> Self {
        Self {
            pending: Mutex::default(),
            timeout: owner.teardown_timeout,
            sleep: owner.sleep,
            cancel,
        }
    }

    pub(super) fn attach(&self, stream: &mut ModelStream) {
        *self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = stream.take_teardown();
    }

    pub(super) fn exhausted(&self) {
        drop(self.take());
    }

    fn take(&self) -> Option<Wait> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub(super) async fn finish(&self) -> Result<(), Error> {
        self.wait(self.cancel.clone()).await
    }

    pub(super) async fn close(&self) -> Result<(), Error> {
        // The operation is already cancelled. Cleanup gets its own timer.
        self.wait(Cancel::new()).await
    }

    async fn wait(&self, cancel: Cancel) -> Result<(), Error> {
        let Some(closing) = self.take() else { return Ok(()) };
        let timer = (self.sleep)(cancel, self.timeout);
        match select(closing, timer).await {
            Either::Left((result, _)) => result,
            Either::Right((result, _)) => {
                result?;
                let message = schedule::timeout_message(policy::ms(self.timeout));
                Err(Error::model(schedule::TIMEOUT_CODE, message))
            }
        }
    }
}
