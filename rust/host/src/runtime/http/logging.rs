//! A logger belongs to the model handle used to open this stream.
use super::{HttpModel, ProviderResponseLogRecord};
use std::{
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
    task::Poll,
};

type Completion = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(super) type Logger = Arc<dyn Fn(ProviderResponseLogRecord) -> Completion + Send + Sync>;

impl HttpModel {
    /// Log each SSE response after decoding. Off by default.
    /// The callback can run concurrently across calls. The response contains
    /// the complete answer and redacted response headers. Delivery awaits the
    /// callback, but a panic does not replace the model result. Cancellation
    /// or dropping the stream can interrupt a pending callback. On interruption
    /// a partial response is offered once without waiting for a pending future.
    pub fn with_response_logger<F, Fut>(mut self, logger: F) -> Self
    where
        F: Fn(ProviderResponseLogRecord) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.settings.logger = Some(Arc::new(move |record| Box::pin(logger(record))));
        self
    }
}

// Give the logger its first poll before control returns to the select on
// reader disposal. An unfinished callback then competes with cancellation.
pub(super) fn begin(logger: Logger, record: ProviderResponseLogRecord) -> Option<Completion> {
    let mut task: Completion = Box::pin(respond(logger, record));
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    task.as_mut().poll(&mut cx).is_pending().then_some(task)
}

/// Wait for a callback that did not complete on its first poll.
pub(super) async fn finish(pending: Option<Completion>) {
    if let Some(completion) = pending {
        completion.await;
    }
}

async fn respond(logger: Logger, record: ProviderResponseLogRecord) {
    let mut task = std::pin::pin!(async move { logger(record).await });
    poll_fn(move |cx| catch_unwind(AssertUnwindSafe(|| task.as_mut().poll(cx))).unwrap_or(Poll::Ready(()))).await;
}

/// Give an interrupted response the same cleanup opportunity as a completed one.
pub(super) struct Driver {
    pub(super) exchange: crate::core::provider_http::call::Exchange,
    pub(super) logger: Option<Logger>,
}

impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(logger) = &self.logger
            && let Some(record) = self.exchange.interrupted_log()
        {
            drop(begin(logger.clone(), record));
        }
    }
}
