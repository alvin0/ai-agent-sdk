//! Drive one FIFO per authenticated conversation without a global execution lock.
use super::{A2aError, AgentCard, SendMessage, ServerCallContext, ServerOptions, Task, TaskStore};
use crate::{Agent, Cancel, MessageSource, Runtime, Session, UserMessage, core::a2a::tasks::TaskOutcome};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, Weak},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Duration, Instant},
};

type Key = (ServerCallContext, String);
type Report = Arc<dyn Fn(&A2aError) + Send + Sync>;
type Result<T> = std::result::Result<T, A2aError>;

/// An A2A executor with scoped, ordered queues. Different conversations run in parallel.
/// Sessions expire after 30 idle minutes by default. Dropping a request cancels its work.
pub struct AgentServer<S> {
    card: AgentCard,
    runtime: Runtime,
    agent: Agent,
    store: Arc<S>,
    sessions: Arc<Mutex<Sessions>>,
    options: ServerOptions,
    report: Report,
}

#[derive(Default)]
struct Sessions {
    slots: HashMap<Key, Slot>,
    active: HashMap<String, (ServerCallContext, Cancel)>,
}

struct Slot {
    last: Instant,
    count: u32,
    sender: mpsc::UnboundedSender<Job>,
}

struct Job {
    task: Task,
    input: UserMessage,
    cancel: Cancel,
    result: oneshot::Sender<Result<Task>>,
}

struct Worker<S> {
    name: String,
    store: Arc<S>,
    sessions: Weak<Mutex<Sessions>>,
    options: ServerOptions,
    report: Report,
    key: Key,
    session: Session,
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
        Self {
            card,
            runtime,
            agent,
            store: Arc::new(store),
            sessions: Arc::default(),
            options: Default::default(),
            report: Arc::new(|_| ()),
        }
    }

    /// Configure executor limits before receiving requests.
    pub fn with_options(mut self, options: ServerOptions) -> Result<Self> {
        options.validate()?;
        self.options = options;
        Ok(self)
    }

    /// Observe private errors without publishing them to the peer. Disabled by default.
    pub fn on_error(mut self, report: impl Fn(&A2aError) + Send + Sync + 'static) -> Self {
        self.report = Arc::new(report);
        self
    }

    /// The publicly advertised identity.
    pub fn agent_card(&self) -> &AgentCard {
        &self.card
    }

    fn sessions(&self) -> Result<MutexGuard<'_, Sessions>> {
        self.sessions
            .lock()
            .map_err(|_| A2aError("A2A session lock failed".into()))
    }

    /// Request cancellation of an active task owned by this caller.
    /// Returns false for hidden, absent or terminal tasks.
    pub fn cancel_task(&self, caller: &ServerCallContext, id: &str) -> Result<bool> {
        caller.validate()?;
        let sessions = self.sessions()?;
        let Some((owner, signal)) = sessions.active.get(id) else {
            return Ok(false);
        };
        if owner != caller {
            return Ok(false);
        }
        signal.cancel("A2A task canceled");
        Ok(true)
    }

    /// Submit work and wait for a terminal snapshot. The worker persists a canceled
    /// task even when the waiting future is dropped, provided the Tokio runtime stays live.
    pub async fn send_message(&self, caller: &ServerCallContext, input: SendMessage) -> Result<Task> {
        caller.validate()?;
        let context = match &input.context_id {
            Some(value) => value.clone(),
            None => identifier()?,
        };
        let task = Task::submitted(identifier()?, context)?;
        let cancel = Cancel::new();
        let (result, receive) = oneshot::channel();
        let work = Job {
            input: UserMessage::new()
                .source(MessageSource::A2aMessage {
                    context_id: task.context_id.clone(),
                    message_id: input.message_id.clone(),
                    task_id: Some(task.id.clone()),
                })
                .text(input.text.clone()),
            task: task.clone(),
            cancel: cancel.clone(),
            result,
        };
        let admission = self.options.input(&input).and_then(|()| self.enqueue(caller, work));
        if let Err(error) = admission {
            (self.report)(&error);
            return task.refuse(self.store.as_ref(), caller).await;
        }
        let mut guard = Interrupt(Some(cancel));
        let result = receive.await.map_err(|_| A2aError("A2A executor stopped".into()))?;
        guard.0 = None;
        result
    }

    fn enqueue(&self, caller: &ServerCallContext, job: Job) -> Result<()> {
        let mut sessions = self.sessions()?;
        let key = (caller.clone(), job.task.context_id.clone());
        let id = job.task.id.clone();
        let cancel = job.cancel.clone();
        self.options
            .admit(sessions.active.len(), &id, sessions.active.contains_key(&id))?;
        let ttl = Duration::from_millis(u64::from(self.options.session_ttl_ms));
        sessions
            .slots
            .retain(|_, slot| slot.count != 0 || slot.last.elapsed() < ttl);
        self.options
            .session(sessions.slots.len(), sessions.slots.get(&key).map(|s| s.count))?;
        if !sessions.slots.contains_key(&key) {
            sessions.slots.insert(key.clone(), self.start(key.clone())?);
        }
        let slot = sessions
            .slots
            .get_mut(&key)
            .ok_or_else(|| A2aError("Missing A2A session".into()))?;
        slot.sender
            .send(job)
            .map_err(|_| A2aError("A2A worker stopped".into()))?;
        slot.count += 1;
        sessions.active.insert(id, (caller.clone(), cancel));
        Ok(())
    }

    fn start(&self, key: Key) -> Result<Slot> {
        let session = self
            .runtime
            .session(&self.agent)
            .open()
            .map_err(|error| A2aError(error.to_string()))?;
        let worker = Worker {
            name: self.card.name.clone(),
            store: self.store.clone(),
            sessions: Arc::downgrade(&self.sessions),
            options: self.options,
            report: self.report.clone(),
            key,
            session,
        };
        // Admission bounds both active and queued jobs before a send.
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::spawn(worker.process(receiver));
        Ok(Slot {
            last: Instant::now(),
            count: 0,
            sender,
        })
    }
}

impl<S: TaskStore> Worker<S> {
    async fn process(mut self, mut queue: mpsc::UnboundedReceiver<Job>) {
        while let Some(job) = queue.recv().await {
            let id = job.task.id.clone();
            let execution = Self::run(&mut self.session, job.input, job.cancel, (&self.options, &self.report));
            let result = job
                .task
                .execute(self.store.as_ref(), &self.key.0, (&self.name, execution))
                .await;
            self.release(&id);
            let _published = job.result.send(result);
        }
    }

    async fn run(
        session: &mut Session,
        input: UserMessage,
        cancel: Cancel,
        (options, report): (&ServerOptions, &Report),
    ) -> TaskOutcome {
        if cancel.reason().is_some() {
            return TaskOutcome::Canceled;
        }
        let result = session.run_with_cancel(input, cancel.clone()).await;
        if cancel.reason().is_some() {
            return TaskOutcome::Canceled;
        }
        let reply = result.map_err(|e| A2aError(e.to_string())).and_then(|response| {
            options.output(&response.text)?;
            Ok(response.text)
        });
        match reply {
            Ok(text) => TaskOutcome::Completed(text),
            Err(error) => {
                report(&error);
                TaskOutcome::Failed
            }
        }
    }

    fn release(&self, id: &str) {
        if let Some(sessions) = self.sessions.upgrade()
            && let Ok(mut sessions) = sessions.lock()
        {
            sessions.active.remove(id);
            if let Some(slot) = sessions.slots.get_mut(&self.key) {
                slot.last = Instant::now();
                slot.count = slot.count.saturating_sub(1);
            }
        }
    }
}

fn identifier() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| A2aError("Could not allocate A2A identifier".into()))?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}
