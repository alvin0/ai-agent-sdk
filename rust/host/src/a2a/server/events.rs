//! Subscribe atomically with the latest published snapshot. Never hold a lock across storage.
use super::{A2aError, AgentServer, Arc, Mutex, Result, ServerCallContext, Task, TaskStore};
pub use crate::core::a2a::handler::TaskEvent;
use tokio::sync::broadcast;

#[derive(Clone)]
pub(super) struct Bus(Arc<Mutex<Channel>>);
struct Channel {
    latest: Option<Task>,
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
    /// Read the next update. A closed sender before the terminal status means storage failed.
    pub async fn next_event(&mut self) -> Result<Option<TaskEvent>> {
        if let Some(task) = self.first.take() {
            return Ok(Some(TaskEvent::Snapshot(task)));
        }
        match self.rx.recv().await {
            Ok(event) => {
                self.terminal = matches!(&event,TaskEvent::Status(task) if !task.active());
                Ok(Some(event))
            }
            Err(broadcast::error::RecvError::Closed) if self.terminal => Ok(None),
            Err(broadcast::error::RecvError::Closed) => Err(A2aError("A2A task store failed".into())),
            Err(broadcast::error::RecvError::Lagged(_)) => Err(A2aError("Missed A2A update".into())),
        }
    }
}
impl Bus {
    pub(super) fn open() -> (Self, TaskStream) {
        // A single execution publishes at most submitted, working, artifact, status.
        let (tx, rx) = broadcast::channel(4);
        (
            Self(Arc::new(Mutex::new(Channel { latest: None, tx }))),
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
