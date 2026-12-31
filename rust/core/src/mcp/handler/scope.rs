//! One cancellation scope per SDK call. Reporter failures cannot replace the operation result.
use super::{McpError, McpHandler};
use crate::composition::IntegrationStatus;
use crate::{mcp::server, run_engine::agent::Cancel};
use futures_util::future::{BoxFuture, Either, select};
use serde::Serialize;
use serde_json::Value;
use std::{panic::AssertUnwindSafe, sync::Arc, time::Duration};

/// Kind of SDK export handling an MCP call.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum McpOperation {
    /// A registered SDK tool.
    Tool,
    /// A generated or session-backed agent.
    Agent,
}

impl McpOperation {
    /// Content-free integration operation name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tool => "tool-call",
            Self::Agent => "agent-call",
        }
    }
    /// Public code and default privacy-preserving message for a failed invocation.
    pub const fn failure(self) -> (&'static str, &'static str) {
        match self {
            Self::Agent => ("AGENT_FAILED", "agent operation failed"),
            Self::Tool => ("TOOL_OPERATION_FAILED", "tool operation failed"),
        }
    }
}

/// The failed operation, without credentials or request content.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerErrorContext {
    /// Tool or agent invocation.
    pub operation: McpOperation,
    /// Registered export name, independent of agent identity.
    pub export_name: String,
    /// JSON-RPC id, rendered as text.
    pub request_id: String,
}

/// Private failure for the server's diagnostic observer.
#[derive(Debug)]
pub enum McpServerFailure {
    /// The SDK invocation failed before returning a result.
    Error(McpError),
    /// The call exceeded the operation budget.
    Timeout,
    /// The caller cancelled the operation.
    Cancelled(String),
}
impl McpServerFailure {
    /// Error name for diagnostics.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Error(_) => "Error",
            Self::Timeout => "TimeoutError",
            Self::Cancelled(_) => "AbortError",
        }
    }
    /// Internal diagnostic. Do not expose to an untrusted client.
    pub fn message(&self) -> &str {
        match self {
            Self::Error(e) => &e.message,
            Self::Timeout => "The operation was aborted due to timeout",
            Self::Cancelled(reason) => reason,
        }
    }
}

type Observer = dyn Fn(McpServerFailure, McpServerErrorContext) -> BoxFuture<'static, ()> + Send + Sync;
type Sleep = dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync;
type Rejection = dyn Fn(McpError) + Send + Sync;

type Finish = Box<dyn FnOnce(IntegrationStatus, Option<String>) + Send>;
type Start = Arc<dyn Fn(McpOperation) -> Finish + Send + Sync>;
pub(super) struct Hooks {
    start: Option<Start>,
    timer: Arc<Sleep>,
    report: Option<Arc<Observer>>,
    reject: Option<Arc<Rejection>>,
}

impl Hooks {
    pub(super) fn new<F: Future<Output = ()> + Send + 'static>(
        timer: impl Fn(Duration) -> F + Send + Sync + 'static,
    ) -> Self {
        Self {
            start: None,
            report: None,
            reject: None,
            timer: Arc::new(move |delay| Box::pin(timer(delay))),
        }
    }
}
impl McpHandler {
    /// Instrument the full invocation. Return a terminal callback for this attempt.
    pub fn on_call<F>(mut self, start: impl Fn(McpOperation) -> F + Send + Sync + 'static) -> Self
    where
        F: FnOnce(IntegrationStatus, Option<String>) + Send + 'static,
    {
        self.hooks.start = Some(Arc::new(move |kind| Box::new(start(kind))));
        self
    }
    /// Receive private errors with a bounded wait. No observer by default.
    pub fn on_error<F: Future<Output = ()> + Send + 'static>(
        mut self,
        report: impl Fn(McpServerFailure, McpServerErrorContext) -> F + Send + Sync + 'static,
    ) -> Self {
        self.hooks.report = Some(Arc::new(move |error, context| Box::pin(report(error, context))));
        self
    }
    /// Receive invalid HTTP envelope diagnostics. Defaults to ignoring them.
    pub fn on_http_error(mut self, reject: impl Fn(McpError) + Send + Sync + 'static) -> Self {
        self.hooks.reject = Some(Arc::new(reject));
        self
    }
    pub(super) fn rejected(&self, reason: String) {
        if let Some(hook) = &self.hooks.reject {
            let _result = std::panic::catch_unwind(AssertUnwindSafe(|| hook(McpError::new(reason))));
        }
    }
    async fn sleep(&self, ms: u32) {
        (self.hooks.timer)(Duration::from_millis(ms.into())).await;
    }
    async fn failed(&self, error: McpServerFailure, context: McpServerErrorContext) -> Value {
        let (code, public) = context.operation.failure();
        let message = if self.options.expose_internal_errors {
            error.message()
        } else {
            public
        };
        let packet = server::failure(code, message);
        if let Some(report) = &self.hooks.report {
            let scope = async {
                report(error, context).await;
            };
            let operation = protected(scope);
            let timer = self.sleep(self.options.observer_timeout_ms);
            let _result = select(std::pin::pin!(operation), std::pin::pin!(timer)).await;
        }
        packet
    }
    pub(super) async fn guarded<F: Future<Output = Result<Value, McpError>>>(
        &self,
        context: McpServerErrorContext,
        cancel: Cancel,
        work: F,
    ) -> Value {
        let finish = self.hooks.start.as_ref().map(|begin| begin(context.operation));
        let timer = self.sleep(self.options.operation_timeout_ms);
        let stop = async {
            let reason = cancel.cancelled();
            match select(std::pin::pin!(reason), std::pin::pin!(timer)).await {
                Either::Left((message, _)) => McpServerFailure::Cancelled(message.into()),
                Either::Right(_) => McpServerFailure::Timeout,
            }
        };
        let operation = protected(work);
        let operation = std::pin::pin!(operation);
        let stop = std::pin::pin!(stop);
        let result = select(operation, stop).await;
        let error = match result {
            Either::Left((Ok(Ok(packet)), _)) => {
                completed(finish, &packet);
                return packet;
            }
            Either::Left((Ok(Err(error)), _)) => McpServerFailure::Error(error),
            Either::Left((Err(_), _)) => McpServerFailure::Error(McpError::new("MCP call panicked")),
            Either::Right((reason, work)) => {
                cancel.cancel(reason.message().to_owned());
                let timer = self.sleep(self.options.teardown_timeout_ms);
                let _settled = select(work, std::pin::pin!(timer)).await;
                reason
            }
        };
        if let Some(done) = finish {
            if cancel.reason().is_some() {
                done(IntegrationStatus::Aborted, None);
            } else {
                done(IntegrationStatus::Error, Some("UNKNOWN".into()));
            }
        }
        self.failed(error, context).await
    }
}

async fn protected<F: Future>(work: F) -> Result<F::Output, ()> {
    let mut work = std::pin::pin!(work);
    std::future::poll_fn(
        |cx| match std::panic::catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(cx))) {
            Ok(result) => result.map(Ok),
            Err(_) => std::task::Poll::Ready(Err(())),
        },
    )
    .await
}

fn completed(finish: Option<Finish>, packet: &Value) {
    if let Some(done) = finish {
        let code = packet.get("failure").and_then(Value::as_str);
        let status = if code.is_some() {
            IntegrationStatus::Error
        } else {
            IntegrationStatus::Success
        };
        done(status, code.map(str::to_owned));
    }
}
