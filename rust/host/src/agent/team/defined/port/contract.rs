//! A team may use a session owned by the application or by the SDK.
use super::super::super::AgentMemberOutcome;
use super::{Cancel, Error, SessionDefinition, UserMessage};
use crate::{Event, Message};
use std::{future::Future, pin::Pin, sync::Arc};

/// A session operation. The implementation may borrow the session until completion.
pub type PortFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

/// User input or an already addressed message, including the sender and team identity.
pub enum TeamInput {
    /// Application-authored user input. The destination session supplies an id.
    User(UserMessage),
    /// Team mail with its original input id and source metadata.
    Mail(Message),
}

impl From<UserMessage> for TeamInput {
    fn from(message: UserMessage) -> Self {
        Self::User(message)
    }
}

type Listener = Arc<dyn Fn(Event) -> PortFuture<'static, ()> + Send + Sync>;

/// One pending turn. Defaults to no event listener and an independent cancellation signal.
#[derive(Default)]
pub struct TeamInvocation {
    pub(in crate::agent::team::defined) scheduled: Option<super::schedule::Scheduled>,
    signal: Cancel,
    listener: Option<Listener>,
}

impl TeamInvocation {
    /// Cancel just this invocation. Does not affect any caller waiting for idle.
    #[must_use]
    pub fn with_cancel(mut self, signal: Cancel) -> Self {
        self.signal = signal;
        self
    }
    /// Receive events in order. Event delivery applies backpressure until the callback returns.
    #[must_use]
    pub fn on_event<F, Fut>(mut self, listener: F) -> Self
    where
        F: Fn(Event) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.listener = Some(Arc::new(move |event| Box::pin(listener(event))));
        self
    }
    /// The full lifetime of this invocation, independent of model-step deadlines.
    pub fn signal(&self) -> &Cancel {
        &self.signal
    }
    /// Forward one event to the owner. Returns immediately if there is no observer.
    pub async fn emit(&self, event: Event) -> Result<(), Error> {
        if let Some(send) = &self.listener {
            send(event).await?;
        }
        Ok(())
    }
}

/// Session operations required by [crate::team::AgentTeam]. Calls never hold the team registry lock.
pub trait TeamSessionPort: Send + Sync {
    /// Agent identity. The id is the default address on attachment.
    fn definition(&self) -> &SessionDefinition;
    /// Stable conversation identifier for this session.
    fn conversation_id(&self) -> &str;
    /// Whether a turn currently owns the session, excluding queued work.
    fn is_running(&self) -> Result<bool, Error>;
    /// Insert input and return the resulting history length. Do not wait for a running turn to finish.
    fn inject(&self, message: TeamInput) -> PortFuture<'_, u32>;
    /// Wait for a running turn. Cancellation stops only this wait.
    fn when_idle(&self, signal: Cancel) -> PortFuture<'_, ()>;
    /// Is the queued work still pending? A port without this information always runs the wake.
    fn has_unanswered_input(&self) -> PortFuture<'_, bool> {
        Box::pin(async { Ok(true) })
    }
    /// A direct invocation may have answered a wake already. No known outcome by default.
    fn last_outcome(&self) -> Result<Option<AgentMemberOutcome>, Error> {
        Ok(None)
    }
    /// Run existing input without adding a user message. Report a typed outcome or a host failure.
    fn run_pending(&self, call: TeamInvocation) -> PortFuture<'_, AgentMemberOutcome>;
}

impl SessionDefinition {
    /// Identify a host session by its agent's stable id.
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }
}
