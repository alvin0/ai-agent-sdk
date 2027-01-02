//! Admission of concurrent input through the same core operation as direct injection.
use super::{Error, Packet, Run};
use crate::UserMessage;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc, oneshot};

struct Delivery {
    message: UserMessage,
    result: oneshot::Sender<Result<u32, Error>>,
}

/// A handle for delivering messages from another task while a run is being driven.
/// Dropping the run releases all waiting senders. The handle does not keep a session alive.
#[derive(Clone)]
pub struct RunHandle(mpsc::Sender<Delivery>);

fn ended() -> Error {
    Error::config("run is no longer accepting input")
}

impl RunHandle {
    /// Wait until the session admits the message. Returns the history count including queued messages.
    /// The run must be polled by another task or joined with this future.
    pub async fn inject(&self, input: impl Into<UserMessage>) -> Result<u32, Error> {
        let (result, receipt) = oneshot::channel();
        self.0
            .send(Delivery {
                message: input.into(),
                result,
            })
            .await
            .map_err(|_| ended())?;
        receipt.await.map_err(|_| ended())?
    }

    /// Wait until this run has settled or its reader has been dropped.
    pub async fn when_idle(&self) {
        self.0.closed().await;
    }
}

pub(super) struct Inbox {
    handle: RunHandle,
    pending: Mutex<mpsc::Receiver<Delivery>>,
}

impl Inbox {
    fn new() -> Arc<Self> {
        let (sender, receiver) = mpsc::channel(1);
        Arc::new(Self {
            handle: RunHandle(sender),
            pending: Mutex::new(receiver),
        })
    }
}

impl Run<'_> {
    /// Obtain a sender bound to just this invocation. No queue is created until the first handle.
    pub fn handle(&mut self) -> RunHandle {
        if self.result.is_some() {
            return Inbox::new().handle.clone();
        }
        self.inbox.get_or_insert_with(Inbox::new).handle.clone()
    }

    pub(super) async fn drive(&mut self) -> Result<Packet, Error> {
        let Some(inbox) = self.inbox.clone().filter(|_| self.active) else {
            return self.advance().await;
        };
        let mut pending = inbox.pending.lock().await;
        loop {
            tokio::select! {
                biased;
                Some(delivery) = pending.recv() => {
                    if !delivery.result.is_closed() {
                        let _ = delivery.result.send(self.inject(delivery.message));
                    }
                }
                packet = self.advance() => return packet,
            }
        }
    }
}

impl super::Session {
    /// Whether committed or injected input still needs an answer.
    pub fn has_unanswered_input(&self) -> bool {
        self.state.has_unanswered_input()
    }

    /// Run on the existing history without appending a fresh prompt.
    pub async fn run_pending(&mut self) -> Result<crate::Response, Error> {
        self.run(crate::UserInput::Pending).await
    }

    /// Stream the answer to prior input. The default policies are those of this session.
    pub fn stream_pending(&mut self) -> Run<'_> {
        self.stream(crate::UserInput::Pending)
    }
}
