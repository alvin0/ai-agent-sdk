//! No spawned tasks. A next() future parks its caller until the engine returns the inner decision.
use super::Task;
use crate::Error;
use std::{future::poll_fn, task::Poll};
use tokio::sync::oneshot::{self, Receiver, Sender};

/// Invoke the remaining before or after handlers once. Dropping this value skips them.
pub struct NextDecision<T>(Sender<Sender<T>>);

impl<T> NextDecision<T> {
    /// Wait for the next handler or the engine default. Fails if the run ends first.
    pub async fn run(self) -> Result<T, Error> {
        let (tx, rx) = oneshot::channel();
        self.0.send(tx).map_err(|_| Error::host("tool review ended"))?;
        rx.await.map_err(|_| Error::host("tool review ended"))
    }
}

pub(super) type Handler<I, T> = Box<dyn Fn(I) -> Layer<T> + Send + Sync>;

pub(super) struct Layer<T> {
    task: Task<T>,
    next: Option<Receiver<Sender<T>>>,
}

pub(super) struct Paused<T>(Task<T>, Sender<T>);

impl<T> Paused<T> {
    pub(super) fn resume(self, answer: T) -> Layer<T> {
        let _ = self.1.send(answer);
        Layer::plain(self.0)
    }
}

impl<T: Send + 'static> Layer<T> {
    pub(super) fn wrap<F, Fut, I>(callback: F) -> Handler<I, T>
    where
        F: Fn(I, NextDecision<T>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = T> + Send + 'static,
    {
        Box::new(move |input| {
            let (tx, rx) = oneshot::channel();
            Layer {
                task: Box::pin(callback(input, NextDecision(tx))),
                next: Some(rx),
            }
        })
    }

    pub(super) async fn advance(&mut self) -> Result<T, Paused<T>> {
        poll_fn(|cx| {
            if let Poll::Ready(value) = self.task.as_mut().poll(cx) {
                return Poll::Ready(Ok(value));
            }
            let Some(next) = &mut self.next else {
                return Poll::Pending;
            };
            let Poll::Ready(answer) = std::pin::Pin::new(next).poll(cx) else {
                return Poll::Pending;
            };
            self.next = None;
            let Ok(reply) = answer else {
                return Poll::Pending;
            };
            let task = std::mem::replace(&mut self.task, Box::pin(std::future::pending()));
            Poll::Ready(Err(Paused(task, reply)))
        })
        .await
    }
}

impl<T> Layer<T> {
    pub(super) fn plain(task: Task<T>) -> Self {
        Self { task, next: None }
    }
}
