//! Drive one FIFO per authenticated conversation without a global execution lock.
mod dispose;
use super::DisposeStatus;
mod events;
mod executor;
mod hooks;
mod http;
mod worker;
use super::{AgentMessage, MessageConfiguration, ServerReply};
pub use executor::{AgentExecutor, DefinedAgentExecutor, TaskPublisher};

#[derive(Default)]
struct Submission {
    prior: Option<Task>,
    configuration: MessageConfiguration,
    history: Option<History>,
}

use super::evidence::{Observer, Scope};
use super::identifier;
use super::{A2aError, AgentCard, SendMessage, ServerCallContext, ServerOptions, Task, TaskState, TaskStore};
use crate::IntegrationStatus;
use crate::{Agent, Cancel, Runtime, Session, UserMessage, core::a2a::tasks::TaskOutcome};
use events::{Bus, Publisher};
pub use events::{TaskEvent, TaskStream};
pub use hooks::TaskContext;
use hooks::{Hook, Report};
pub use http::ServerBody;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::{
    sync::{oneshot, watch},
    time::{Duration, Instant},
};

use crate::core::a2a::handler::{History, Incoming, Method};
type Key = (ServerCallContext, String);
type Opening = crate::core::a2a::opening::Opening<Session, hooks::Work<Result<Session>>>;
type SessionCell = Arc<tokio::sync::Mutex<Opening>>;
type Result<T> = std::result::Result<T, A2aError>;

/// An A2A executor with scoped, ordered queues. Different conversations run in parallel.
/// Sessions expire after 30 idle minutes by default. Dropping a request cancels its work.
pub struct AgentServer<S> {
    executor: Arc<dyn executor::Dispatch>,
    extended: Option<AgentCard>,
    card: AgentCard,
    create: Hook<Session>,
    owner: Hook<ServerCallContext>,
    shutdown: tokio::sync::OnceCell<DisposeStatus>,
    store: Arc<S>,
    sessions: Arc<Mutex<Sessions>>,
    options: ServerOptions,
    report: Report,
    events: Observer,
    logger: Option<crate::observability::Logger>,
}

#[derive(Default)]
struct Sessions {
    disposed: bool,
    slots: HashMap<Key, Slot>,
    active: HashMap<String, Active>,
}
struct Active {
    key: Option<Key>,
    owner: ServerCallContext,
    signal: Cancel,
    bus: Bus,
    finished: watch::Sender<Option<Task>>,
}

struct Slot {
    last: Instant,
    order: VecDeque<Ticket>,
    session: SessionCell,
}

struct Ticket {
    id: String,
    ready: Option<oneshot::Sender<()>>,
}

impl Slot {
    fn advance(&mut self) {
        if let Some(active) = self.order.front_mut()
            && let Some(ready) = active.ready.take()
        {
            let _delivered = ready.send(());
        }
    }

    fn count(&self) -> u32 {
        u32::try_from(self.order.len()).unwrap_or(u32::MAX)
    }
}

struct Job {
    context: Arc<TaskContext>,
    bus: Bus,
    result: oneshot::Sender<Result<Option<ServerReply>>>,
    log: Arc<Mutex<Option<Scope>>>,
}

struct Worker<S> {
    executor: Arc<dyn executor::Dispatch>,
    name: String,
    store: Arc<S>,
    sessions: Arc<Mutex<Sessions>>,
    options: ServerOptions,
    report: Report,
    create: Hook<Session>,
    owner: Hook<ServerCallContext>,
}

struct Interrupt(Option<Cancel>);

impl Drop for Interrupt {
    fn drop(&mut self) {
        if let Some(signal) = self.0.take() {
            signal.cancel("A2A request dropped");
        }
    }
}

impl<S: TaskStore + 'static> AgentServer<S> {
    /// Start with an empty conversation cache. The caller owns runtime shutdown.
    pub fn new(card: AgentCard, runtime: Runtime, agent: Agent, store: S) -> Self {
        Self::configured(
            card,
            store,
            Arc::new(move |_| {
                Box::pin(std::future::ready(
                    runtime.session(&agent).open().map_err(|e| A2aError(e.to_string())),
                ))
            }),
        )
    }
    fn configured(card: AgentCard, store: S, create: Hook<Session>) -> Self {
        Self {
            card,
            create,
            executor: Arc::new(DefinedAgentExecutor),
            extended: None,
            owner: Arc::new(|ctx| Box::pin(std::future::ready(Ok(ctx.caller.clone())))),
            shutdown: Default::default(),
            store: Arc::new(store),
            sessions: Arc::default(),
            options: Default::default(),
            report: Arc::new(|_, _| Box::pin(std::future::ready(()))),
            events: Observer::default(),
            logger: None,
        }
    }

    /// Configure executor limits before receiving requests.
    pub fn with_options(mut self, options: ServerOptions) -> Result<Self> {
        options.validate()?;
        self.options = options;
        Ok(self)
    }

    /// Receive ordered integration operation records without request or response content. Disabled by default.
    pub fn on_evidence(mut self, callback: impl Fn(crate::OperationEvidence) + Send + Sync + 'static) -> Self {
        self.events = Observer::new(callback);
        self
    }

    /// Send server integration records to an SDK logger in addition to the observer. Disabled by default.
    pub fn logger(mut self, logger: crate::observability::Logger) -> Self {
        self.logger = Some(logger);
        self
    }

    fn scope(&self, names: &[&str]) -> Scope {
        self.events.scoped(self.logger.clone()).server(names)
    }

    /// The publicly advertised identity.
    pub fn agent_card(&self) -> &AgentCard {
        &self.card
    }

    /// Access the installed store, including when this server owns the only reference.
    pub fn task_store(&self) -> &S {
        &self.store
    }

    fn sessions(&self) -> Result<MutexGuard<'_, Sessions>> {
        self.sessions
            .lock()
            .map_err(|_| A2aError("A2A session lock failed".into()))
    }

    /// Request cancellation of an active task owned by this caller.
    /// Returns false for hidden, absent or terminal tasks.
    pub fn cancel_task(&self, caller: &ServerCallContext, id: &str) -> Result<bool> {
        self.interrupt(caller, id).map(|pending| pending.is_some())
    }

    fn interrupt(&self, caller: &ServerCallContext, id: &str) -> Result<Option<watch::Receiver<Option<Task>>>> {
        caller.validate()?;
        let (receiver, first) = {
            let sessions = self.sessions()?;
            let Some(active) = sessions.active.get(id).filter(|active| &active.owner == caller) else {
                return Ok(None);
            };
            let receiver = active.finished.subscribe();
            let first = active.signal.reason().is_none();
            active.signal.cancel("A2A task canceled");
            (receiver, first)
        };
        if first {
            self.scope(&["cancel"]).finish(IntegrationStatus::Success);
        }
        Ok(Some(receiver))
    }

    /// Cancel a visible queued or working task and wait for the terminal save.
    /// Returns None for absent, hidden and already finished tasks.
    pub async fn cancel_and_wait(&self, caller: &ServerCallContext, id: &str) -> Result<Option<Task>> {
        let Some(mut saved) = self.interrupt(caller, id)? else {
            return Ok(None);
        };
        saved
            .changed()
            .await
            .map_err(|_| A2aError("A2A task store failed".into()))?;
        let task = saved.borrow_and_update().clone();
        Ok(task)
    }

    /// Submit work and wait for a terminal snapshot. The worker persists a canceled
    /// task even when the waiting future is dropped, provided the Tokio runtime stays live.
    pub async fn send_message(&self, caller: &ServerCallContext, input: SendMessage) -> Result<Task> {
        match self.send(caller, input).await? {
            ServerReply::Task(task) => Ok(task),
            ServerReply::Message(_) => Err(A2aError("The executor returned a direct message".into())),
        }
    }

    /// Wait for either a direct message or a stored task.
    pub async fn send(&self, caller: &ServerCallContext, input: SendMessage) -> Result<ServerReply> {
        self.dispatch(caller, input, Submission::default())
            .await?
            .wait()
            .await?
            .ok_or_else(|| A2aError("A2A executor did not publish a task".into()))
    }

    /// Start a task and receive its submitted snapshot and all later updates.
    pub async fn send_message_stream(&self, caller: &ServerCallContext, input: SendMessage) -> Result<TaskStream> {
        Ok(self.dispatch(caller, input, Submission::default()).await?.stream)
    }

    async fn dispatch(
        &self,
        caller: &ServerCallContext,
        input: SendMessage,
        submission: Submission,
    ) -> Result<Pending> {
        caller.validate()?;
        let context = match &input.context_id {
            Some(value) => value.clone(),
            None => identifier()?,
        };
        let id = match &submission.prior {
            Some(task) => task.id.clone(),
            None => identifier()?,
        };
        let mut task = Task::submitted(id, context)?;
        task.history = submission.history;
        let cancel = Cancel::new();
        let (result, receive) = oneshot::channel();
        let (bus, stream) = Bus::open(self.options.max_buffered_events);
        let log = Arc::new(Mutex::new(Some(self.scope(&["request", "execute"]))));
        let context = Arc::new(TaskContext {
            previous: submission.prior,
            configuration: submission.configuration,
            task: task.clone(),
            input,
            signal: cancel.clone(),
            caller: caller.clone(),
        });
        let job = Job {
            context,
            bus: bus.clone(),
            result,
            log: log.clone(),
        };
        let receive = if let Err(error) = self.reserve(job) {
            worker::finish(&log, IntegrationStatus::Error);
            let store = Publisher(self.store.clone(), bus);
            let (tx, rx) = oneshot::channel();
            task.failure = Some(self.options.failure(&error));
            let _published = tx.send(task.refuse(&store, caller).await.map(ServerReply::Task).map(Some));
            rx
        } else {
            receive
        };
        Ok(Pending {
            cancel,
            receive,
            stream,
        })
    }

    fn reserve(&self, job: Job) -> Result<()> {
        let mut sessions = self.sessions()?;
        let ctx = &job.context;
        let id = &ctx.task.id;
        self.options.admit(
            sessions.active.len(),
            id,
            (sessions.active.contains_key(id), sessions.disposed),
        )?;
        sessions.active.insert(
            id.clone(),
            Active {
                owner: ctx.caller.clone(),
                key: None,
                bus: job.bus.clone(),
                signal: ctx.signal.clone(),
                finished: watch::Sender::new(None),
            },
        );
        drop(sessions);
        let worker = Worker {
            executor: self.executor.clone(),
            name: self.card.name.clone(),
            store: self.store.clone(),
            sessions: self.sessions.clone(),
            options: self.options,
            report: self.report.clone(),
            owner: self.owner.clone(),
            create: self.create.clone(),
        };
        worker.start(job);
        Ok(())
    }
}

struct Pending {
    cancel: Cancel,
    receive: oneshot::Receiver<Result<Option<ServerReply>>>,
    stream: TaskStream,
}
impl Pending {
    async fn wait(self) -> Result<Option<ServerReply>> {
        drop(self.stream);
        let mut guard = Interrupt(Some(self.cancel));
        let result = self
            .receive
            .await
            .map_err(|_| A2aError("A2A executor stopped".into()))?;
        guard.0 = None;
        result
    }
}
