//! Subscribe atomically with the latest published snapshot. Never hold a lock across storage.
use super::{A2aError, AgentServer, Arc, Mutex, Result, ServerCallContext, Task, TaskStore};
use super::{AgentMessage, ServerReply};
use crate::core::a2a::fault::DeliveryFault;
pub use crate::core::a2a::handler::TaskEvent;
use crate::core::a2a::publication::Publication;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::broadcast;

#[derive(Clone)]
pub(super) struct Bus(Arc<Mutex<Channel>>);
struct Channel {
    latest: Option<Task>,
    message: Option<AgentMessage>,
    capacity: u16,
    finished: Arc<AtomicBool>,
    tx: broadcast::Sender<Arc<TaskEvent>>,
}

/// One submitted or current task, followed by updates until the final status.
/// Dropping a subscription does not cancel work.
pub struct TaskStream {
    first: Option<Task>,
    terminal: bool,
    capacity: u16,
    finished: Arc<AtomicBool>,
    rx: broadcast::Receiver<Arc<TaskEvent>>,
}
impl TaskStream {
    pub(super) fn snapshot(task: Task) -> Self {
        let (_, mut stream) = Bus::open(1);
        stream.first = Some(task);
        stream.terminal = true;
        stream
    }
    pub(super) async fn initial(&mut self) -> Result<ServerReply> {
        match self.next_event().await? {
            Some(TaskEvent::Snapshot(task)) => Ok(ServerReply::Task(task)),
            Some(TaskEvent::Message(value)) => Ok(ServerReply::Message(value)),
            _ => Err(A2aError("A2A executor did not publish a task".into())),
        }
    }

    /// Read through the last published update, even if the executor ends in a working state.
    /// A reader over the configured backlog limit fails independently of the other subscribers.
    pub async fn next_event(&mut self) -> Result<Option<TaskEvent>> {
        self.receive().await.map_err(Into::into)
    }
    pub(super) async fn receive(&mut self) -> std::result::Result<Option<TaskEvent>, DeliveryFault> {
        if let Some(task) = self.first.take() {
            return Ok(Some(TaskEvent::Snapshot(task)));
        }
        if self.terminal {
            return Ok(None);
        }
        match self.rx.recv().await {
            Ok(event) => {
                let event = Arc::unwrap_or_clone(event);
                self.terminal = matches!(&event, TaskEvent::Message(_))
                    || matches!(&event,TaskEvent::Status(task) if !task.active());
                Ok(Some(event))
            }
            Err(broadcast::error::RecvError::Closed) if self.terminal || self.finished.load(Ordering::Acquire) => {
                Ok(None)
            }
            Err(broadcast::error::RecvError::Closed) => Err(DeliveryFault::Store),
            Err(broadcast::error::RecvError::Lagged(_)) => {
                self.terminal = true;
                Err(DeliveryFault::Lagged(self.capacity))
            }
        }
    }
}
impl Bus {
    pub(super) fn message(&self, value: AgentMessage) -> Result<()> {
        let mut bus = self.0.lock().map_err(|_| A2aError("A2A publisher failed".into()))?;
        if bus.latest.is_some() || bus.message.is_some() {
            return Err(A2aError("A2A message must be the only event".into()));
        }
        bus.message = Some(value.clone());
        let _listeners = bus.tx.send(Arc::new(TaskEvent::Message(value)));
        Ok(())
    }
    pub(super) fn result(&self) -> Result<Option<ServerReply>> {
        let bus = self.0.lock().map_err(|_| A2aError("A2A publisher failed".into()))?;
        bus.finished.store(true, Ordering::Release);
        Ok(bus
            .message
            .clone()
            .map(ServerReply::Message)
            .or_else(|| bus.latest.clone().map(ServerReply::Task)))
    }
    pub(super) fn open(capacity: u16) -> (Self, TaskStream) {
        let (tx, rx) = broadcast::channel(usize::from(capacity));
        let finished = Arc::new(AtomicBool::new(false));
        (
            Self(Arc::new(Mutex::new(Channel {
                latest: None,
                capacity,
                finished: finished.clone(),
                message: None,
                tx,
            }))),
            TaskStream {
                terminal: false,
                first: None,
                rx,
                capacity,
                finished,
            },
        )
    }
    fn subscribe(&self) -> Result<TaskStream> {
        let bus = self.0.lock().map_err(|_| A2aError("A2A subscription failed".into()))?;
        if bus.latest.as_ref().is_some_and(|t| !t.active()) {
            return Err(missing());
        }
        Ok(TaskStream {
            terminal: false,
            first: bus.latest.clone(),
            rx: bus.tx.subscribe(),
            capacity: bus.capacity,
            finished: bus.finished.clone(),
        })
    }
}

fn missing() -> A2aError {
    A2aError("Task not found".into())
}

pub(super) struct Publisher<S>(pub(super) Arc<S>, pub(super) Bus);
impl<S: TaskStore> TaskStore for Publisher<S> {
    async fn load(&self, id: &str, caller: &ServerCallContext) -> Result<Option<Task>> {
        self.0.load(id, caller).await
    }
    async fn save(&self, task: &Task, caller: &ServerCallContext) -> Result<()> {
        self.commit(task, caller, None).await
    }
}
impl<S: TaskStore> Publisher<S> {
    pub(super) async fn commit(
        &self,
        base: &Task,
        caller: &ServerCallContext,
        update: Option<Publication>,
    ) -> Result<()> {
        let (task, events) = if let Some(change) = update {
            let mut task = self.next(base, &change)?;
            let event = task.apply(change)?;
            (task, vec![event])
        } else {
            (base.clone(), TaskEvent::published(base))
        };
        self.0.save(&task, caller).await?;
        let mut channel = self.1.0.lock().map_err(|_| A2aError("A2A event bus failed".into()))?;
        channel.latest = Some(task);
        for event in events {
            let _listeners = channel.tx.send(Arc::new(event));
        }
        Ok(())
    }
    fn next(&self, base: &Task, change: &Publication) -> Result<Task> {
        if matches!(change, Publication::Snapshot) {
            return Ok(base.clone());
        }
        let channel = self.1.0.lock().map_err(|_| A2aError("A2A event bus failed".into()))?;
        channel
            .latest
            .clone()
            .ok_or_else(|| A2aError("Publish the initial A2A task before updates".into()))
    }
}
impl<S: TaskStore + 'static> AgentServer<S> {
    /// Subscribe to a queued or executing task belonging to this caller.
    pub async fn subscribe_to_task(&self, caller: &ServerCallContext, id: &str) -> Result<TaskStream> {
        caller.validate()?;
        self.sessions()?
            .active
            .get(id)
            .filter(|active| &active.owner == caller)
            .ok_or_else(missing)?
            .bus
            .subscribe()
    }
}
