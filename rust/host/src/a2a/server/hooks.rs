//! Application callbacks for task-local ownership and session selection.
use super::{A2aError, AgentServer, Cancel, Result, SendMessage, ServerCallContext, Session, Task, TaskStore};
use std::{pin::Pin, sync::Arc};

pub(super) type Work<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub(super) type Hook<T> = Arc<dyn Fn(Arc<TaskContext>) -> Work<Result<T>> + Send + Sync>;
pub(super) type Report = Arc<dyn Fn(A2aError, Arc<TaskContext>) -> Work<()> + Send + Sync>;

/// The request that selected this conversation. Always scoped to the verified caller.
#[non_exhaustive]
pub struct TaskContext {
    /// Configuration received with the request. Defaults to blocking delivery and full history.
    pub configuration: super::MessageConfiguration,
    /// Previously stored task when the sender continues paused work.
    pub previous: Option<Task>,
    /// Task identity and submitted snapshot.
    pub task: Task,
    /// User message with the supplied attachments.
    pub input: SendMessage,
    /// Identity from the request host, independent of any custom session key.
    pub caller: ServerCallContext,
    /// Signals cancellation by a peer, disposal or deadline.
    pub signal: Cancel,
}

impl<S: TaskStore + 'static> AgentServer<S> {
    /// Override how a new conversation is opened. Defaults to the supplied runtime and agent.
    pub fn create_session(
        self,
        factory: impl Fn(&ServerCallContext, &Task) -> Result<Session> + Send + Sync + 'static,
    ) -> Self {
        self.create_session_async(move |ctx| std::future::ready(factory(&ctx.caller, &ctx.task)))
    }

    /// Open a conversation once. The callback receives the first caller's signal.
    /// Another task waiting for this conversation can finish opening it after the first leaves.
    /// The last interruption drops an unfinished factory unless disposal is already waiting for it.
    pub fn create_session_async<F>(mut self, factory: impl Fn(Arc<TaskContext>) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<Session>> + Send + 'static,
    {
        self.create = Arc::new(move |ctx| Box::pin(factory(ctx)));
        self
    }

    /// Partition conversations by another verified identity. Stored tasks remain scoped to the caller.
    pub fn session_owner(
        self,
        owner: impl Fn(&ServerCallContext, &Task) -> Result<ServerCallContext> + Send + Sync + 'static,
    ) -> Self {
        self.session_owner_async(move |ctx| std::future::ready(owner(&ctx.caller, &ctx.task)))
    }

    /// Resolve the owner within the task deadline. By default use the verified principal.
    pub fn session_owner_async<F>(mut self, owner: impl Fn(Arc<TaskContext>) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = Result<ServerCallContext>> + Send + 'static,
    {
        self.owner = Arc::new(move |ctx| Box::pin(owner(ctx)));
        self
    }

    /// Report execution errors within the observer timeout. No callback by default.
    pub fn on_error(self, report: impl Fn(&A2aError) + Send + Sync + 'static) -> Self {
        let report = Arc::new(report);
        self.on_task_error(move |e, _| {
            let handler = report.clone();
            async move {
                let _observed = tokio::task::spawn_blocking(move || handler(&e)).await;
            }
        })
    }

    /// Receive an execution error and its caller. Replaces any earlier error callback.
    pub fn on_task_error<F>(mut self, report: impl Fn(A2aError, Arc<TaskContext>) -> F + Send + Sync + 'static) -> Self
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.report = Arc::new(move |e, ctx| Box::pin(report(e, ctx)));
        self
    }
}
