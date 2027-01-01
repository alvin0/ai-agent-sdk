//! Durable tool execution. The caller chooses a trusted identity and id per operation.
//! A failed backend or commit leaves the claim unresolved. No path retries automatically.
mod bodies;
mod conclusion;
pub(crate) mod drive;
mod ports;
pub use conclusion::ToolCompletion;
mod provenance;
mod result;
/// Scheduler data passed to a host when execution wrappers or deadlines are present.
pub use super::{authorization::PolicyId, tool_deadline::ToolDeadline};
pub use bodies::execution_chain;
pub(crate) use provenance::Author;
pub use provenance::{ToolMetadata, needs_failure_meta};

use super::{
    ToolMode, ToolResult,
    agent::{Cancel, Error, ToolReview},
};
use drive::{Port, Receipt, Rejection};
use ports::{Backend, Store};
use serde::Serialize;
use serde_json::{Map, Value};
use std::{future::Future, pin::Pin, sync::Arc};

/// Whether cancellation requires cooperation from the tool.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCancellation {
    /// The default local runner signals cancellation to the tool.
    #[default]
    Cooperative,
    /// The backend can stop the operation independently.
    Forced,
}

/// Boundary the runtime enforces for an external resource.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolAccess {
    /// Inherit the host's permissions by default.
    #[default]
    Host,
    /// A subset of the host's permissions.
    Restricted,
    /// The resource is unavailable.
    None,
}

/// Resource cleanup after the backend returns.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ToolCleanup {
    /// The local runner makes no guarantee.
    #[default]
    BestEffort,
    /// The backend guarantees cleanup.
    Guaranteed,
}

/// Guarantees of this backend. Defaults describe the local process.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct ToolExecutionCapabilities {
    /// Cooperative unless forced cancellation is available.
    pub cancellation: ToolCancellation,
    /// Filesystem access, host by default.
    pub filesystem: ToolAccess,
    /// Network access, host by default.
    pub network: ToolAccess,
    /// Cleanup, best effort by default.
    pub cleanup: ToolCleanup,
}

/// A durable operation independent of a single model call. All fields participate in replay.
/// Equality ignores object order and compares finite numbers as JavaScript doubles. Array order matters.
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolOperation {
    /// Stable host ID, 1 to 512 UTF-16 code units.
    pub operation_id: String,
    /// Registered tool name.
    pub tool_name: String,
    /// Validated arguments after any changes authorized by policy.
    pub args: Value,
    /// Authenticated identity supplied by the application.
    pub identity: Map<String, Value>,
}

impl PartialEq for ToolOperation {
    fn eq(&self, other: &Self) -> bool {
        self.operation_id == other.operation_id
            && self.tool_name == other.tool_name
            && crate::js_json::canonical::equivalent(&self.args, &other.args)
            && crate::js_json::canonical::object(&self.identity, &other.identity)
    }
}

/// Facts supplied to the backend after authorization and any required claim.
pub struct ToolExecutionRequest {
    /// The same snapshot that was submitted to the store, also present without persistence.
    pub operation: ToolOperation,
    /// Cooperative cancellation for this execution.
    pub signal: Cancel,
}

/// The outcome of an atomic claim. Existing claims are never executed again.
#[derive(Clone, Debug)]
pub enum ToolOperationClaim {
    /// This caller exclusively owns a new operation.
    Claimed,
    /// The store durably accepted a result.
    Completed {
        /// Original arguments and identity.
        operation: ToolOperation,
        /// Result before post-policy.
        result: Box<ToolResult>,
    },
    /// The operation needs reconciliation before anyone can rely on its result.
    Unknown {
        /// Previously recorded input.
        operation: ToolOperation,
    },
}

impl ToolOperationClaim {
    /// Recover the exact stored operation and its result before post-policy.
    pub fn completed(operation: ToolOperation, result: ToolResult) -> Self {
        Self::Completed {
            operation,
            result: Box::new(result),
        }
    }
}

/// A caller's durable operation journal. The default has no journal.
pub trait ToolExecutionStore: Send + Sync + 'static {
    /// Claim an id atomically, or return the existing operation and its known status.
    fn claim(
        &self,
        operation: &ToolOperation,
        signal: Cancel,
    ) -> impl Future<Output = Result<ToolOperationClaim, Error>> + Send;
    /// Persist a result before resolving. A failed write must leave the outcome unknown.
    fn complete(
        &self,
        operation: &ToolOperation,
        result: &ToolResult,
        signal: Cancel,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Deferred local execution. A remote backend can ignore this future entirely.
pub type LocalTool = Pin<Box<dyn Future<Output = Result<ToolResult, Error>> + Send>>;

/// Backend for an authorized operation. Local execution is the default.
pub trait ToolExecutionBackend: Send + Sync + 'static {
    /// Stable backend name.
    fn id(&self) -> &str;
    /// Guarantees enforced by this backend, independent of authorization.
    fn capabilities(&self) -> ToolExecutionCapabilities;
    /// Execute remotely or await the local continuation once.
    /// Return a tool error to stop the run or a host error to report an ordinary backend failure.
    /// Return a failed tool result for an operation whose failure should be persisted.
    fn execute(
        &self,
        request: ToolExecutionRequest,
        local: LocalTool,
    ) -> impl Future<Output = Result<ToolResult, Error>> + Send;
}

/// Default backend. No isolation is implied.
#[derive(Default)]
pub struct LocalToolExecutionBackend;

impl ToolExecutionBackend for LocalToolExecutionBackend {
    fn id(&self) -> &str {
        "local"
    }
    fn capabilities(&self) -> ToolExecutionCapabilities {
        ToolExecutionCapabilities::default()
    }
    async fn execute(&self, _request: ToolExecutionRequest, local: LocalTool) -> Result<ToolResult, Error> {
        local.await
    }
}

type Identifier = Arc<dyn Fn(&ToolReview) -> String + Send + Sync>;

/// An execution interceptor installed after approval and before post-policy.
#[derive(Clone)]
pub struct ToolExecution {
    identity: Arc<Map<String, Value>>,
    id: Identifier,
    backend: Arc<dyn Backend>,
    store: Option<Arc<dyn Store>>,
}

impl ToolExecution {
    /// Supply trusted identity and a deterministic operation id. Defaults to local execution without persistence.
    pub fn new<F>(identity: impl Serialize, operation_id: F) -> Result<Self, Error>
    where
        F: Fn(&ToolReview) -> String + Send + Sync + 'static,
    {
        let Value::Object(identity) = serde_json::to_value(identity).map_err(|e| Error::config(e.to_string()))? else {
            return Err(Error::config("execution identity must be an object"));
        };
        Ok(Self {
            identity: Arc::new(identity),
            id: Arc::new(operation_id),
            backend: Arc::new(LocalToolExecutionBackend),
            store: None,
        })
    }

    /// Replace the local backend.
    pub fn backend(mut self, backend: impl ToolExecutionBackend) -> Self {
        self.backend = Arc::new(backend);
        self
    }

    /// Require an atomic claim and durable completion. No store is used by default.
    pub fn store(mut self, store: impl ToolExecutionStore) -> Self {
        self.store = Some(Arc::new(store));
        self
    }

    /// Execute an already authorized call. Apply post-policy to the answer, including on replay.
    pub async fn execute(
        &self,
        call: ToolReview,
        local: impl Future<Output = Result<ToolResult, Error>> + Send + 'static,
    ) -> Result<ToolResult, Error> {
        drive::drive(ports::Invocation {
            config: self,
            call,
            local: Some(Box::pin(local)),
        })
        .await
    }
}

/// Only an affirmative concurrency classification allows overlapping calls.
pub fn execution_mode_of(safe: Option<bool>) -> ToolMode {
    match safe {
        Some(true) => ToolMode::Parallel,
        _ => ToolMode::Exclusive,
    }
}
