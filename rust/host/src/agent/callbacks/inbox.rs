//! Keep pending replies alive across interrupted reads. The shared queue owns identity and response admission.
use crate::{
    Error, SessionBuilder, UserInputDecision, UserInputRequest,
    core::run_engine::agent::pending::{Scope, Waiting},
};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use tokio::sync::oneshot::{self, Sender};

type Listener = Arc<dyn Fn(&UserInputRequest) + Send + Sync>;
struct Inbox {
    waiting: Waiting<UserInputRequest, Sender<UserInputDecision>>,
    listeners: Vec<Listener>,
}

impl Inbox {
    fn lock(inner: &Mutex<Self>) -> MutexGuard<'_, Self> {
        inner.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

/// A queue shared by question callbacks. Each outstanding reply belongs to one request id.
#[derive(Clone)]
pub struct InteractiveUserInputBroker(Arc<Mutex<Inbox>>);

/// Drops the listener when released. It does not withdraw pending prompts.
#[must_use]
pub struct UserInputSubscription(Weak<Mutex<Inbox>>, Listener);

impl Drop for UserInputSubscription {
    fn drop(&mut self) {
        if let Some(inner) = self.0.upgrade() {
            Inbox::lock(&inner).listeners.retain(|v| !Arc::ptr_eq(v, &self.1));
        }
    }
}

struct Registration(InteractiveUserInputBroker, Arc<UserInputRequest>);

impl Drop for Registration {
    fn drop(&mut self) {
        Inbox::lock(&self.0.0).waiting.forget(&self.1);
    }
}

impl Default for InteractiveUserInputBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveUserInputBroker {
    /// Allow at most 1,024 pending questions across all sessions.
    pub fn new() -> Self {
        Self::create(Waiting::standard("user-input"))
    }

    /// Choose a positive pending limit. Defaults to 1,024.
    pub fn with_max_pending(limit: u64) -> Result<Self, Error> {
        Ok(Self::create(Waiting::new("user-input", Some(limit))?))
    }

    fn create(waiting: Waiting<UserInputRequest, Sender<UserInputDecision>>) -> Self {
        Self(Arc::new(Mutex::new(Inbox {
            waiting,
            listeners: Vec::new(),
        })))
    }

    /// Notify this observer after registration and without holding the queue lock.
    pub fn on_request(&self, listener: impl Fn(&UserInputRequest) + Send + Sync + 'static) -> UserInputSubscription {
        let listener: Listener = Arc::new(listener);
        Inbox::lock(&self.0).listeners.push(listener.clone());
        UserInputSubscription(Arc::downgrade(&self.0), listener)
    }

    /// Outstanding questions in publication order. Reading does not claim them.
    pub fn pending(&self) -> Vec<Arc<UserInputRequest>> {
        Inbox::lock(&self.0).waiting.pending()
    }

    /// Register immediately. Dropping the returned future withdraws only this request.
    pub fn request(
        &self,
        request: Arc<UserInputRequest>,
    ) -> Result<impl Future<Output = UserInputDecision> + Send + use<>, Error> {
        let (sender, receiver) = oneshot::channel();
        let listeners = {
            let mut queue = Inbox::lock(&self.0);
            queue.waiting.register(request.clone(), sender)?;
            queue.listeners.clone()
        };
        let registration = Registration(self.clone(), request.clone());
        for listener in listeners {
            listener(&request);
        }
        Ok(async move {
            let _registration = registration;
            receiver.await.unwrap_or(UserInputDecision::Abort)
        })
    }

    /// Submit matching answers. An invalid answer leaves the request pending.
    pub fn resolve(&self, id: &str, answer: impl Into<UserInputDecision>) -> bool {
        let answer = answer.into();
        let wake = Inbox::lock(&self.0).waiting.take_answer(id, &answer);
        wake.is_some_and(|waiter| waiter.send(answer).is_ok())
    }

    /// Withdraw all outstanding questions. Future requests are unaffected.
    pub fn abort_all(&self) {
        let requests = Inbox::lock(&self.0).waiting.abort(Scope::All);
        for waiter in requests {
            let _ = waiter.send(UserInputDecision::Abort);
        }
    }
}

impl SessionBuilder {
    /// Route questions to a shared interactive queue. Replaces the previous user-input handler.
    pub fn user_input_broker(mut self, broker: InteractiveUserInputBroker) -> Self {
        self.handlers.ask = Some(Box::new(move |request| Ok(Box::pin(broker.request(request)?))));
        self
    }
}
