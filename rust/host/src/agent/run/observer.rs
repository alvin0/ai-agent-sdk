//! The run and its ordered sink share a lifetime. Dropping the caller's
//! future interrupts both without leaving a callback task behind.
use super::{Error, Event, Response, Run};
use std::time::Duration;

impl Run<'_> {
    /// Finish the run while delivering its remaining events to an async callback.
    /// Each callback has its own timeout (30 seconds by default). An error or
    /// timeout leaves the result and all subsequent deliveries intact. A full
    /// channel slows the producer until the observer can read another event.
    pub async fn on_event<F, Fut>(mut self, timeout: Option<Duration>, mut observer: F) -> Result<Response, Error>
    where
        F: FnMut(Event) -> Fut,
        Fut: Future<Output = Result<(), Error>>,
    {
        let window = Event::observer_timeout(timeout)?;
        let (events, mut reader) = tokio::sync::mpsc::channel(16);
        let produce = async move {
            while let Some(event) = self.next().await {
                let _ = events.send(event?).await;
            }
            self.finish().await
        };
        let consume = async {
            while let Some(event) = reader.recv().await {
                let _ = tokio::time::timeout(window, observer(event)).await;
            }
        };
        let (answer, ()) = tokio::join!(produce, consume);
        answer
    }
}
