//! Host waiters for SDK-issued requests. Only futures and listeners live here.
use super::{SessionBuilder, callbacks::Task};
use crate::core::{
    run_engine::agent::pending::{Scope, Waiting},
    tool::approval::persist,
};
use crate::{Approval, ApprovalDecision, Error, StoreFuture};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use tokio::sync::oneshot::{self, Sender};

/// An append-only approval journal. Recovery must issue a new request, even after an allow.
pub trait ApprovalStateStore: Send + Sync {
    /// Persist the request before consuming any answer. Registration has already happened.
    fn save_pending(&self, request: Arc<Approval>) -> StoreFuture<'_, ()>;
    /// Persist the answer before the tool or turn can proceed.
    fn save_decision(&self, request: Arc<Approval>, decision: ApprovalDecision) -> StoreFuture<'_, ()>;
}

type Listener = Arc<dyn Fn(&InteractiveApprovalBroker, &Approval) + Send + Sync>;
type Decision = Result<ApprovalDecision, Error>;

struct State {
    waiters: Waiting<Approval, Sender<ApprovalDecision>>,
    listeners: Vec<Listener>,
}

/// An interactive broker shared across sessions. Dropping a running turn removes its waiter.
#[derive(Clone)]
pub struct InteractiveApprovalBroker(Arc<Mutex<State>>);

/// Listener registration. Drop to unsubscribe without changing outstanding requests.
#[must_use]
pub struct ApprovalSubscription {
    state: Weak<Mutex<State>>,
    listener: Listener,
}

impl Drop for ApprovalSubscription {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            lock(&state).listeners.retain(|v| !Arc::ptr_eq(v, &self.listener));
        }
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Registration(InteractiveApprovalBroker, Arc<Approval>);

impl Drop for Registration {
    fn drop(&mut self) {
        lock(&self.0.0).waiters.forget(&self.1);
    }
}

impl Default for InteractiveApprovalBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl InteractiveApprovalBroker {
    /// Park at most 1,024 requests, shared across all users of this broker.
    pub fn new() -> Self {
        Self::create(Waiting::standard("approval"))
    }

    /// Set a positive capacity. Defaults to 1,024.
    pub fn with_max_pending(limit: u64) -> Result<Self, Error> {
        Ok(Self::create(Waiting::new("approval", Some(limit))?))
    }

    fn create(waiters: Waiting<Approval, Sender<ApprovalDecision>>) -> Self {
        Self(Arc::new(Mutex::new(State {
            waiters,
            listeners: Vec::new(),
        })))
    }

    /// Observe new requests in registration order. The listener can resolve a request synchronously.
    pub fn on_request<F>(&self, listener: F) -> ApprovalSubscription
    where
        F: Fn(&Self, &Approval) + Send + Sync + 'static,
    {
        let listener: Listener = Arc::new(listener);
        lock(&self.0).listeners.push(listener.clone());
        ApprovalSubscription {
            state: Arc::downgrade(&self.0),
            listener,
        }
    }

    /// Outstanding requests, oldest first.
    pub fn pending(&self) -> Vec<Arc<Approval>> {
        lock(&self.0).waiters.pending()
    }

    /// Answer by SDK identity. Returns false if already settled, cancelled or unknown.
    pub fn resolve(&self, id: &str, decision: ApprovalDecision) -> bool {
        let pending = lock(&self.0).waiters.resolve(id);
        pending.is_some_and(|sender| sender.send(decision).is_ok())
    }

    /// Withdraw requests from a single run.
    pub fn abort_run(&self, run_id: &str) {
        self.abort(Scope::Run(run_id));
    }

    /// Withdraw requests from the given session.
    pub fn abort_session(&self, conversation_id: &str) {
        self.abort(Scope::Session(conversation_id));
    }

    /// Withdraw every outstanding request.
    pub fn abort_all(&self) {
        self.abort(Scope::All);
    }

    fn abort(&self, scope: Scope<'_>) {
        let pending = lock(&self.0).waiters.abort(scope);
        for sender in pending {
            let _ = sender.send(ApprovalDecision::Abort);
        }
    }

    fn register(&self, approval: Arc<Approval>) -> Result<Task<Decision>, Error> {
        let (tx, rx) = oneshot::channel();
        let listeners = {
            let mut state = lock(&self.0);
            if !state.waiters.register(approval.clone(), tx)? {
                return Ok(Box::pin(std::future::ready(Ok(ApprovalDecision::Abort))));
            }
            state.listeners.clone()
        };
        let registration = Registration(self.clone(), approval.clone());
        for listener in listeners {
            listener(self, &approval);
        }
        Ok(Box::pin(async move {
            let _registration = registration;
            tokio::select! {
                biased;
                answer=rx=>match answer {
                    Ok(decision) => Ok(decision),
                    Err(_) if approval.call.context.cancel.reason().is_some() => Ok(ApprovalDecision::Abort),
                    Err(_) => Err(Error::host("approval waiter closed")),
                },
                _=approval.call.context.cancel.cancelled()=>Ok(ApprovalDecision::Abort),
            }
        }))
    }
}

#[derive(Clone)]
enum Source {
    Interactive(InteractiveApprovalBroker),
    Custom(Arc<dyn Fn(Arc<Approval>) -> Task<Decision> + Send + Sync>),
}

/// An approval broker with an optional approval journal. Sessions have no broker by default.
#[derive(Clone)]
pub struct ApprovalBroker {
    source: Source,
    store: Option<Arc<dyn ApprovalStateStore>>,
}

impl From<InteractiveApprovalBroker> for ApprovalBroker {
    fn from(broker: InteractiveApprovalBroker) -> Self {
        Self {
            source: Source::Interactive(broker),
            store: None,
        }
    }
}

impl ApprovalBroker {
    /// Invoke a caller-provided broker for each request, without persistence by default.
    /// The callback registers immediately. Dropping the returned future withdraws the request.
    pub fn new<F, Fut>(broker: F) -> Self
    where
        F: Fn(Arc<Approval>) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<ApprovalDecision, Error>> + Send + 'static,
    {
        Self {
            source: Source::Custom(Arc::new(move |request| Box::pin(broker(request)))),
            store: None,
        }
    }

    /// Answer all new requests with the specified decision.
    pub fn fixed(decision: ApprovalDecision) -> Self {
        Self::new(move |_| std::future::ready(Ok(decision)))
    }

    /// Save requests and answers to this journal. Replaces the previous journal.
    pub fn with_persistence(mut self, store: impl ApprovalStateStore + 'static) -> Self {
        self.store = Some(Arc::new(store));
        self
    }

    /// Submit a fresh request outside a session. Registration is immediate, even before polling.
    /// The request is consumed, and dropping the returned future withdraws its waiter.
    pub fn request(&self, request: ApprovalRequest) -> StoreFuture<'static, ApprovalDecision> {
        self.decide(request.0)
    }

    fn decide(&self, request: Approval) -> StoreFuture<'static, ApprovalDecision> {
        let request = Arc::new(request);
        let pending: Task<Decision> = match &self.source {
            Source::Interactive(broker) => broker
                .register(request.clone())
                .unwrap_or_else(|e| Box::pin(std::future::ready(Err(e)))),
            Source::Custom(broker) => broker(request.clone()),
        };
        let Some(store) = self.store.clone() else {
            return pending;
        };
        Box::pin(async move {
            let opening = store.save_pending(request.clone());
            persist(opening, pending, |decision| store.save_decision(request, decision)).await
        })
    }
}

impl SessionBuilder {
    /// Install a broker. Replaces any previous approvals or approve callback.
    pub fn approvals(mut self, broker: impl Into<ApprovalBroker>) -> Self {
        let broker = broker.into();
        self.handlers.approve = Some(Box::new(move |request| {
            let answer = broker.decide(request);
            Box::pin(async move { answer.await.map(ApprovalDecision::answer) })
        }));
        self
    }
}

/// A fresh approval request. Moving it into [ApprovalBroker::request] consumes its identity.
pub struct ApprovalRequest(Approval);

impl ApprovalRequest {
    /// Issue a standalone request with no run, session or reason. Uses the tool context's cancellation.
    pub fn new(call: crate::ToolReview) -> Result<Self, Error> {
        Ok(Self(Approval {
            run_id: None,
            conversation_id: None,
            call,
            reason: None,
            id: super::clock::random_identity::<16>(&super::clock::Entropy)?,
        }))
    }

    /// The SDK-issued identity, distinct from the provider's call id.
    pub fn id(&self) -> &str {
        &self.0.id
    }

    /// Associate this request with a run for scoped withdrawal. Unscoped by default.
    #[must_use]
    pub fn run_id(mut self, id: impl Into<String>) -> Self {
        self.0.run_id = Some(id.into());
        self
    }

    /// Associate this request with a conversation. Unscoped by default.
    #[must_use]
    pub fn conversation_id(mut self, id: impl Into<String>) -> Self {
        self.0.conversation_id = Some(id.into());
        self
    }

    /// Explain the request to the approver. No reason by default.
    #[must_use]
    pub fn reason(mut self, text: impl Into<String>) -> Self {
        self.0.reason = Some(text.into());
        self
    }
}
