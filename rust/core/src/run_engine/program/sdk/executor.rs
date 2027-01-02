//! Caller-provided program executors.
use super::{CodeModeBridge, CodeModeError, CodeModeLimits, ProgramTool, ProgramWaitEvents, WaitSubscription};
use crate::code_mode::CodeModeRunResult;
use crate::run_engine::agent::Cancel;
/// A captured invocation with exactly the tools it may call.
pub struct CodeModeRequest {
    pub(super) waits: Option<ProgramWaitEvents>,
    /// Model-supplied program.
    pub code: String,
    /// Optional trusted prelude.
    pub prelude: Option<String>,
    /// Tools in grant order.
    pub catalog: Vec<ProgramTool>,
    /// Host and guest limits.
    pub limits: CodeModeLimits,
    /// Cancellation shared with child tools.
    pub signal: Cancel,
}

impl CodeModeRequest {
    /// Create a standalone request with default limits, no tools, prelude or wait source.
    pub fn new(code: impl Into<String>, signal: Cancel) -> Self {
        Self {
            code: code.into(),
            signal,
            limits: CodeModeLimits::default(),
            prelude: None,
            catalog: Vec::new(),
            waits: None,
        }
    }

    /// Subscribe to human approval and input waits. A standalone execution has no person to wait for.
    pub fn on_wait(&self, listener: impl Fn(bool) + Send + Sync + 'static) -> Option<WaitSubscription> {
        self.waits.as_ref().map(|events| events.listen(listener))
    }
}

/// Supply an isolated executor. Enforce CPU and memory limits in the guest,
/// and stop the guest when cancelled or when the returned future is dropped.
pub trait CodeModeExecutor: Send + Sync {
    /// Diagnostic name. Application executors default to "custom".
    fn id(&self) -> &str {
        "custom"
    }

    /// Release caller-owned resources. By default there is nothing to release.
    /// The owner calls this once after all sessions sharing this executor have ended.
    fn close(&self) -> impl Future<Output = std::result::Result<(), CodeModeError>> + Send {
        std::future::ready(Ok(()))
    }

    /// How descriptors describe the guest's tool calls. Defaults to asynchronous calls.
    fn call_style(&self) -> crate::code_mode::CallStyle {
        crate::code_mode::CallStyle::Async
    }

    /// Execute one program. The bridge is its only tool capability.
    fn execute(
        &self,
        request: CodeModeRequest,
        bridge: &mut CodeModeBridge<'_>,
    ) -> impl Future<Output = CodeModeRunResult> + Send;
}
