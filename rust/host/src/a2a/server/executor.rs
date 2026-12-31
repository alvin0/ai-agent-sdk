//! Application executors and the session executor share the same scoped publisher.
use super::{
    A2aError, AgentCard, AgentServer, Arc, Job, Publisher, Result, Task, TaskContext, TaskState, TaskStore, Worker,
};
use crate::core::a2a::publication::{Publication, TaskArtifact};
use std::{
    pin::Pin,
    sync::atomic::{AtomicBool, Ordering},
};
use tokio::time::Instant;

type Work<'a> = Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

/// Execute tasks without requiring a model. The caller receives the latest published task or a direct message.
/// The operation is dropped on cancellation or timeout. The default cancellation publishes a canceled task.
pub trait AgentExecutor: Send + Sync + 'static {
    /// Execute a new turn. Returned application errors become public failed-task messages.
    /// Return diagnostics safe for the peer. Publisher and session storage errors are kept private.
    fn execute(&self, context: &TaskContext, publisher: &TaskPublisher<'_>) -> impl Future<Output = Result<()>> + Send;

    /// Finish peer cancellation. Override for application-specific cleanup.
    fn cancel_task(
        &self,
        context: &TaskContext,
        publisher: &TaskPublisher<'_>,
    ) -> impl Future<Output = Result<()>> + Send {
        async move {
            let mut task = context.task.clone();
            task.state = TaskState::Canceled;
            publisher.publish(&task).await
        }
    }
}

/// The default session executor. Wrappers can run it using the original request and publisher.
pub struct DefinedAgentExecutor;
impl AgentExecutor for DefinedAgentExecutor {
    async fn execute(&self, context: &TaskContext, publisher: &TaskPublisher<'_>) -> Result<()> {
        publisher.check(&context.task)?;
        publisher.delegated.store(true, Ordering::Release);
        let result = publisher.port.run().await;
        publisher.delegated.store(false, Ordering::Release);
        result.inspect_err(|_| publisher.private.store(true, Ordering::Release))
    }
}

/// Writes to the current caller's store and atomically announces the committed task to subscribers.
/// Updates after the final status or a request for input are ignored for the rest of this execution.
pub struct TaskPublisher<'a> {
    bus: &'a super::Bus,
    port: &'a dyn Output,
    context: &'a TaskContext,
    delegated: AtomicBool,
    private: AtomicBool,
    publishing: tokio::sync::Mutex<()>,
}
impl TaskPublisher<'_> {
    fn check(&self, task: &Task) -> Result<()> {
        if task.id != self.context.task.id || task.context_id != self.context.task.context_id {
            return Err(A2aError("Cannot publish another task".into()));
        }
        Ok(())
    }
    /// Publish a direct agent message as the sole response, without writing to the task store.
    pub fn message(&self, id: &str, parts: Vec<crate::a2a::TaskPart>) -> Result<()> {
        self.bus.message(super::AgentMessage {
            message_id: id.into(),
            context_id: self.context.task.context_id.clone(),
            parts,
        })
    }
    /// Publish a snapshot with this task and conversation id. Storage failures stop delivery.
    pub async fn publish(&self, task: &Task) -> Result<()> {
        self.commit(task, None).await
    }

    /// Publish a complete task event with no implicit timestamps or answer. Use before status or artifact updates.
    pub async fn snapshot(&self, task: &Task) -> Result<()> {
        self.commit(task, Some(Publication::Snapshot)).await
    }

    /// Persist the status and optional message. The message remains in the task history.
    pub async fn status(&self, state: TaskState, message: Option<super::AgentMessage>) -> Result<()> {
        self.commit(&self.context.task, Some(Publication::Status(state, message)))
            .await
    }

    /// Add or replace an artifact, or append parts to its previous value. Send only this fragment to observers.
    pub async fn artifact(&self, artifact: TaskArtifact, append: bool, last_chunk: bool) -> Result<()> {
        self.commit(
            &self.context.task,
            Some(Publication::Artifact {
                artifact,
                append,
                last_chunk,
            }),
        )
        .await
    }

    async fn commit(&self, task: &Task, change: Option<Publication>) -> Result<()> {
        self.check(task)?;
        let _guard = self.publishing.lock().await;
        self.port
            .save(task, change)
            .await
            .inspect_err(|_| self.private.store(true, Ordering::Release))
    }

    async fn outcome(&self, result: Result<()>) -> Result<()> {
        match result {
            Ok(()) => Ok(()),
            Err(error) if self.private.load(Ordering::Acquire) => Err(error),
            Err(error) => {
                let mut task = self.context.task.clone();
                task.execution_error(error);
                self.publish(&task).await
            }
        }
    }
}

pub(super) trait Dispatch: Send + Sync {
    fn call<'a>(&'a self, publisher: &'a TaskPublisher<'a>, cancel: bool) -> Work<'a>;
}
impl<T: AgentExecutor> Dispatch for T {
    fn call<'a>(&'a self, publisher: &'a TaskPublisher<'a>, cancel: bool) -> Work<'a> {
        if cancel {
            Box::pin(self.cancel_task(publisher.context, publisher))
        } else {
            Box::pin(self.execute(publisher.context, publisher))
        }
    }
}
trait Output: Sync {
    fn save<'a>(&'a self, task: &'a Task, change: Option<Publication>) -> Work<'a>;
    fn run(&self) -> Work<'_>;
}
struct Channel<'a, S> {
    worker: &'a Worker<S>,
    job: &'a Job,
    end: Instant,
}
impl<S: TaskStore> Output for Channel<'_, S> {
    fn save<'a>(&'a self, task: &'a Task, change: Option<Publication>) -> Work<'a> {
        Box::pin(async move {
            let publisher = Publisher(self.worker.store.clone(), self.job.bus.clone());
            publisher.commit(task, &self.job.context.caller, change).await
        })
    }
    fn run(&self) -> Work<'_> {
        Box::pin(async move { self.worker.drive(self.job, self.end).await.map(|_| ()) })
    }
}

impl<S: TaskStore> Worker<S> {
    pub(super) async fn execute(&self, job: &Job, end: Instant) -> Result<Option<super::ServerReply>> {
        let channel = Channel { worker: self, job, end };
        let publisher = TaskPublisher {
            bus: &job.bus,
            port: &channel,
            context: &job.context,
            delegated: AtomicBool::new(false),
            private: AtomicBool::new(false),
            publishing: Default::default(),
        };
        let mut run = self.executor.call(&publisher, false);
        // The default executor settles its own cancellation, including while queued.
        tokio::select! {
            biased;
            result=&mut run=>publisher.outcome(result).await?,
            _=job.context.signal.cancelled()=>{
                if publisher.delegated.load(Ordering::Acquire){ self.settle(run).await?; }
                else{
                    drop(run);
                    tokio::time::timeout_at(end,self.executor.call(&publisher,true)).await
                        .map_err(|_|A2aError("A2A cancellation expired".into()))??;
                }
            },
            ()=tokio::time::sleep_until(end)=>{
                if publisher.delegated.load(Ordering::Acquire){ self.settle(run).await?; }
                else{
                    drop(run);
                    let mut task=job.context.task.clone();
                    if let super::TaskOutcome::Failed(error)=self.expired(&job.context).await{
                        task.failure=Some(error);
                    }
                    task.state=TaskState::Failed;
                    publisher.publish(&task).await?;
                }
            }
        }
        job.bus.result()
    }

    async fn settle(&self, run: Work<'_>) -> Result<()> {
        let grace = std::time::Duration::from_millis(u64::from(self.options.observer_timeout_ms));
        tokio::time::timeout(grace, run)
            .await
            .map_err(|_| A2aError("A2A executor did not settle".into()))?
    }
}

impl<S: TaskStore + 'static> AgentServer<S> {
    /// Serve tasks with a custom executor and no SDK runtime or session by default.
    pub fn from_executor(card: AgentCard, executor: impl AgentExecutor, store: S) -> Self {
        Self::configured(
            card,
            store,
            Arc::new(|_| Box::pin(async { Err(A2aError("No A2A session factory".into())) })),
        )
        .with_executor(executor)
    }
    /// Replace or wrap the default session executor before serving requests.
    pub fn with_executor(mut self, executor: impl AgentExecutor) -> Self {
        self.executor = Arc::new(executor);
        self
    }
}
