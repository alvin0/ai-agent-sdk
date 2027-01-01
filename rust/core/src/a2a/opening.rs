//! Only the wait for a conversation belongs to an individual A2A task.
use super::peer::A2aError;

/// Who may interrupt an admission callback. Owner resolution is per task by default.
#[derive(Clone, Copy)]
pub enum Interest {
    /// Resolve the caller before choosing a conversation.
    Task,
    /// All tasks waiting for this conversation use the same result.
    Conversation,
}

impl Interest {
    /// A waiting task can leave without interrupting another task's opening.
    pub fn abandon(self, last: bool) -> bool {
        matches!(self, Self::Task) || last
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn callback(self) -> &'static str {
        match self {
            Self::Task => "sessionOwner",
            Self::Conversation => "createSession",
        }
    }
}

/// An ordered session queue shares one creation and its outcome. Initially empty.
#[derive(Default)]
pub enum Opening<S, F> {
    /// A conversation reserved before starting its factory.
    #[default]
    Vacant,
    /// The first waiter's callback can be resumed by another waiter.
    Pending(F),
    /// The session used by all tasks in arrival order.
    Ready(S),
    /// Existing waiters see the same rejection.
    Rejected(String),
}

impl<S, F: Future<Output = Result<S, A2aError>> + Unpin> Opening<S, F> {
    /// Start a factory on first use, otherwise wait for the existing one.
    pub async fn acquire(&mut self, create: impl FnOnce() -> F) -> Result<(), A2aError> {
        if matches!(self, Self::Vacant) {
            *self = Self::Pending(create());
        }
        self.settle().await;
        if let Self::Rejected(message) = self {
            return Err(A2aError(message.clone()));
        }
        Ok(())
    }

    /// Wait for an existing opening during disposal. Never starts one.
    pub async fn settle(&mut self) {
        if let Self::Pending(factory) = self {
            *self = match factory.await {
                Ok(session) => Self::Ready(session),
                Err(error) => Self::Rejected(error.0),
            };
        }
    }

    /// Access the session after successful admission.
    pub fn session(&mut self) -> Option<&mut S> {
        if let Self::Ready(session) = self {
            Some(session)
        } else {
            None
        }
    }

    /// Discard unfinished work only when the last waiter goes away.
    pub fn retire(&self, last: bool) -> bool {
        !matches!(self, Self::Ready(_)) && Interest::Conversation.abandon(last)
    }
}
