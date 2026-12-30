//! Subscribe atomically with the latest published snapshot. Never hold a lock across storage.
use super::{A2aError, AgentServer, Arc, Mutex, Result, ServerCallContext, Task, TaskStore};
use super::{AgentMessage, ServerReply};
pub use crate::core::a2a::handler::TaskEvent;
use tokio::sync::broadcast;

#[derive(Clone)]
pub(super) struct Bus(Arc<Mutex<Channel>>);
struct Channel {
    latest: Option<Task>,
    message: Option<AgentMessage>,
    tx: broadcast::Sender<TaskEvent>,
}

/// One submitted or current task, followed by updates until the final status.
/// Dropping a subscription does not cancel work.
pub struct TaskStream {
    first: Option<Task>,
    terminal: bool,
    rx: broadcast::Receiver<TaskEvent>,
}
impl TaskStream {
    pub(super) fn snapshot(task: Task) -> Self {
        let (_, mut stream) = Bus::open();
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

    /// Read the next update. A closed sender before the terminal status means storage failed.
    pub async fn next_event(&mut self) -> Result<Option<TaskEvent>> {
        if let Some(task) = self.first.take() {
            return Ok(Some(TaskEvent::Snapshot(task)));
        }
        match self.rx.recv().await {
            Ok(event) => {
                self.terminal = matches!(&event, TaskEvent::Message(_))
                    || matches!(&event,TaskEvent::Status(task) if !task.active());
                Ok(Some(event))
            }
            Err(broadcast::error::RecvError::Closed) if self.terminal => Ok(None),
            Err(broadcast::error::RecvError::Closed) => Err(A2aError("A2A task store failed".into())),
            Err(broadcast::error::RecvError::Lagged(_)) => Err(A2aError("Missed A2A update".into())),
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
        let _listeners = bus.tx.send(TaskEvent::Message(value));
        Ok(())
    }
    pub(super) fn result(&self) -> Result<ServerReply> {
        let bus = self.0.lock().map_err(|_| A2aError("A2A publisher failed".into()))?;
        if let Some(message) = &bus.message {
            return Ok(ServerReply::Message(message.clone()));
        }
        bus.latest
            .clone()
            .filter(|task| !task.active())
            .map(ServerReply::Task)
            .ok_or_else(|| A2aError("A2A executor stopped before completion".into()))
    }
    pub(super) fn open() -> (Self, TaskStream) {
        // The default executor publishes submitted, working, artifact and status.
        let (tx, rx) = broadcast::channel(4);
        (
            Self(Arc::new(Mutex::new(Channel {
                latest: None,
                message: None,
                tx,
            }))),
            TaskStream {
                terminal: false,
                first: None,
                rx,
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
        self.0.save(task, caller).await?;
        let mut channel = self.1.0.lock().map_err(|_| A2aError("A2A event bus failed".into()))?;
        channel.latest = Some(task.clone());
        for event in TaskEvent::published(task) {
            let _listeners = channel.tx.send(event);
        }
        Ok(())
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
