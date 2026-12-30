//! Task states, content and ownership.
use super::{messages, peer::A2aError, policy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

/// Sender of an A2A protocol message. Serde uses the protocol names on JSON transports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    /// Unknown numeric role.
    #[serde(rename = "UNRECOGNIZED")]
    Unrecognized,
    /// No role supplied.
    #[serde(rename = "ROLE_UNSPECIFIED")]
    Unspecified,
    /// Message sent to the agent.
    #[serde(rename = "ROLE_USER")]
    User,
    /// Message from the agent.
    #[serde(rename = "ROLE_AGENT")]
    Agent,
}

impl Role {
    /// Protocol number for hosts using numeric enums.
    pub const fn number(self) -> i64 {
        match self {
            Self::Unrecognized => -1,
            Self::Unspecified => 0,
            Self::User => 1,
            Self::Agent => 2,
        }
    }
}

/// A2A lifecycle states in their wire representation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    /// An unknown numeric state.
    #[serde(rename = "UNRECOGNIZED")]
    Unrecognized,
    /// No state has been selected.
    #[serde(rename = "TASK_STATE_UNSPECIFIED")]
    Unspecified,
    /// Queued for execution.
    #[serde(rename = "TASK_STATE_SUBMITTED")]
    Submitted,
    /// The agent is running.
    #[serde(rename = "TASK_STATE_WORKING")]
    Working,
    /// Successful terminal state.
    #[serde(rename = "TASK_STATE_COMPLETED")]
    Completed,
    /// Terminal execution failure.
    #[serde(rename = "TASK_STATE_FAILED")]
    Failed,
    /// Cancelled task.
    #[serde(rename = "TASK_STATE_CANCELED")]
    Canceled,
    /// Additional input needed.
    #[serde(rename = "TASK_STATE_INPUT_REQUIRED")]
    InputRequired,
    /// Request refused.
    #[serde(rename = "TASK_STATE_REJECTED")]
    Rejected,
    /// Authentication needed.
    #[serde(rename = "TASK_STATE_AUTH_REQUIRED")]
    AuthRequired,
}

impl TaskState {
    /// Protocol number used in task snapshots.
    pub const fn number(self) -> i64 {
        match self {
            Self::Unrecognized => -1,
            Self::Unspecified => 0,
            Self::Submitted => 1,
            Self::Working => 2,
            Self::Completed => 3,
            Self::Failed => 4,
            Self::Canceled => 5,
            Self::InputRequired => 6,
            Self::Rejected => 7,
            Self::AuthRequired => 8,
        }
    }
    pub(super) fn from_number(number: i64) -> Option<Self> {
        [
            Self::Unrecognized,
            Self::Unspecified,
            Self::Submitted,
            Self::Working,
            Self::Completed,
            Self::Failed,
            Self::Canceled,
            Self::InputRequired,
            Self::Rejected,
            Self::AuthRequired,
        ]
        .into_iter()
        .find(|state| state.number() == number)
    }
}

/// A typed artifact payload.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "$case", content = "value", rename_all = "lowercase")]
#[non_exhaustive]
pub enum PartContent {
    /// UTF-8 text.
    Text(String),
    /// Reference to remote data.
    Url(String),
    /// An application-defined structured part.
    Data(serde_json::Value),
    /// Inline binary content encoded as base64.
    Raw(String),
}

/// One artifact part in protocol order.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TaskPart {
    /// Text or attachment.
    pub content: PartContent,
    /// Type of content.
    pub media_type: String,
    /// File name, empty for text.
    pub filename: String,
}

impl TaskPart {
    /// Build a part without a filename.
    pub fn new(content: PartContent, media_type: impl Into<String>) -> Self {
        Self {
            content,
            media_type: media_type.into(),
            filename: String::new(),
        }
    }
}

/// One server-side task snapshot, suitable for persistence.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Task {
    /// Unique task id.
    pub id: String,
    /// Stable conversation id.
    pub context_id: String,
    /// Current status.
    pub state: TaskState,
    /// Final artifact parts. Empty before completion.
    pub parts: Vec<TaskPart>,
    /// Application-managed status messages and artifacts. Absent for the built-in agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Box<super::publication::TaskOutput>>,
    /// Original message and reply identity for tasks submitted via JSON-RPC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<super::handler::History>,
    /// Error message safe to send to this caller. Absent before failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

/// Terminal outcome before publishing the final snapshot.
pub enum TaskOutcome {
    /// Answer to publish in an artifact.
    Completed(String),
    /// Failure with a public explanation.
    Failed(String),
    /// Canceled by a caller or transport.
    Canceled,
}
impl Task {
    /// Open a task for a conversation. The initial state is submitted.
    pub fn submitted(id: String, context_id: String) -> Result<Self, A2aError> {
        policy::key(&json!(context_id), "A2A context id", true).map_err(A2aError)?;
        Ok(Self {
            id,
            context_id,
            state: TaskState::Submitted,
            parts: Vec::new(),
            history: None,
            output: None,
            failure: None,
        })
    }

    /// Persist the submitted, working and final snapshots. Poll the run only
    /// after the store accepts the working transition.
    pub async fn drive(
        self,
        store: &impl TaskStore,
        caller: &ServerCallContext,
        (name, run): (&str, impl Future<Output = Result<String, A2aError>>),
    ) -> Result<Self, A2aError> {
        let result = async move {
            match run.await {
                Ok(answer) => TaskOutcome::Completed(answer),
                Err(_) => TaskOutcome::Failed(super::server::FAILURE.into()),
            }
        };
        self.execute(store, caller, (name, result)).await
    }

    /// Store a refused submission without starting a run or disclosing the error.
    pub async fn refuse(mut self, store: &impl TaskStore, caller: &ServerCallContext) -> Result<Self, A2aError> {
        caller.validate()?;
        let reason = self.failure.take();
        store.save(&self, caller).await?;
        self.failure = reason;
        self.state = TaskState::Failed;
        store.save(&self, caller).await?;
        Ok(self)
    }

    /// Publish lifecycle transitions including cancellation on the same storage port.
    pub async fn execute(
        self,
        store: &impl TaskStore,
        caller: &ServerCallContext,
        (name, run): (&str, impl Future<Output = TaskOutcome>),
    ) -> Result<Self, A2aError> {
        self.queued(store, caller, (name, std::future::ready(Ok(())), |()| run))
            .await
    }

    /// Persist submission before waiting for the conversation. A canceled waiter
    /// goes straight to a terminal snapshot without starting a model or tool.
    pub async fn queued<T, F: Future<Output = TaskOutcome>>(
        mut self,
        store: &impl TaskStore,
        caller: &ServerCallContext,
        (name, ready, run): (&str, impl Future<Output = Result<T, TaskOutcome>>, impl FnOnce(T) -> F),
    ) -> Result<Self, A2aError> {
        caller.validate()?;
        store.save(&self, caller).await?;
        enum Stop {
            Store(A2aError),
            BeforeRun(TaskOutcome),
        }
        let admission = async { ready.await.map_err(Stop::BeforeRun) };
        let working = async {
            self.state = TaskState::Working;
            store.save(&self, caller).await.map_err(Stop::Store)
        };
        let outcome = match super::executor::sequence(admission, working, run).await {
            Ok(outcome) | Err(Stop::BeforeRun(outcome)) => outcome,
            Err(Stop::Store(error)) => return Err(error),
        };
        match outcome {
            TaskOutcome::Completed(answer) => self.complete(name, &answer)?,
            TaskOutcome::Failed(message) => {
                self.failure = Some(message);
                self.state = TaskState::Failed;
            }
            TaskOutcome::Canceled => self.state = TaskState::Canceled,
        }
        store.save(&self, caller).await?;
        Ok(self)
    }

    /// Is the task still open for subscriptions?
    pub fn active(&self) -> bool {
        matches!(self.state, TaskState::Submitted | TaskState::Working)
    }
    /// Present a public executor error in the A2A task format, without an artifact.
    pub fn execution_error(&mut self, error: A2aError) {
        self.parts.clear();
        self.failure = Some(format!("Agent execution error: {error}"));
        self.state = TaskState::Failed;
    }
    /// Format the final answer as the shared agent artifact.
    pub fn complete(&mut self, name: &str, text: &str) -> Result<(), A2aError> {
        let context = json!({"contextId":self.context_id,"taskId":self.id});
        let artifact = messages::artifact(&context, name, &json!(self.id), &json!(text));
        let parts = artifact.pointer("/artifact/parts").cloned().unwrap_or_default();
        self.parts = serde_json::from_value(parts)?;
        self.state = TaskState::Completed;
        Ok(())
    }
}

/// Caller identity supplied by a trusted server transport.
/// Scopes isolate tasks by tenant and principal, including when task ids collide.
#[derive(Clone, Hash, PartialEq, Eq)]
pub struct ServerCallContext {
    /// Tenant of this request.
    pub tenant: String,
    /// Authenticated user or service identity.
    pub principal: String,
    authenticated: bool,
}

impl ServerCallContext {
    /// Identify a caller after authenticating it in the transport.
    pub fn authenticated(tenant: &str, user: &str) -> Self {
        Self {
            tenant: tenant.into(),
            principal: user.into(),
            authenticated: true,
        }
    }

    /// An unauthenticated principal, partitioned from authenticated principals of the same name.
    pub fn anonymous(tenant: &str) -> Self {
        Self {
            tenant: tenant.into(),
            principal: super::capacity::ANONYMOUS.into(),
            authenticated: false,
        }
    }
    /// Whether the host verified this identity.
    pub const fn is_authenticated(&self) -> bool {
        self.authenticated
    }

    /// Reject identities outside the session key limit.
    pub fn validate(&self) -> Result<(), A2aError> {
        policy::key(&json!(self.principal), "A2A principal", true).map_err(A2aError)?;
        Ok(())
    }
}

/// Persistent storage port. Implementations must partition reads and writes by caller.
pub trait TaskStore: Send + Sync {
    /// Query one caller's tasks. Stores without listing support return a private failure by default.
    fn list(
        &self,
        _query: &super::list::ListTasksRequest,
        _scope: &ServerCallContext,
    ) -> impl Future<Output = Result<super::list::TaskPage, A2aError>> + Send {
        std::future::ready(Err(A2aError("This task store does not implement list".into())))
    }
    /// Retrieve a visible task, returning None for an absent or hidden id.
    fn load(&self, id: &str, scope: &ServerCallContext) -> impl Future<Output = Result<Option<Task>, A2aError>> + Send;
    /// Upsert the snapshot within this scope.
    fn save(&self, task: &Task, scope: &ServerCallContext) -> impl Future<Output = Result<(), A2aError>> + Send;
}

type Records = HashMap<(ServerCallContext, String), Task>;

/// Cloneable, process-local task storage. Data is retained until the store is dropped.
#[derive(Default, Clone)]
pub struct InMemoryTaskStore(Arc<Mutex<Records>>);

impl InMemoryTaskStore {
    fn records(&self) -> Result<std::sync::MutexGuard<'_, Records>, A2aError> {
        self.0.lock().map_err(|_| A2aError("Task store lock failed".into()))
    }
}

impl TaskStore for InMemoryTaskStore {
    async fn list(
        &self,
        query: &super::list::ListTasksRequest,
        scope: &ServerCallContext,
    ) -> Result<super::list::TaskPage, A2aError> {
        let tasks = self
            .records()?
            .iter()
            .filter(|((caller, _), _)| caller == scope)
            .map(|(_, task)| task.clone())
            .collect();
        Ok(query.page(tasks))
    }
    async fn load(&self, id: &str, scope: &ServerCallContext) -> Result<Option<Task>, A2aError> {
        Ok(self.records()?.get(&(scope.clone(), id.to_owned())).cloned())
    }
    async fn save(&self, task: &Task, scope: &ServerCallContext) -> Result<(), A2aError> {
        self.records()?.insert((scope.clone(), task.id.clone()), task.clone());
        Ok(())
    }
}
