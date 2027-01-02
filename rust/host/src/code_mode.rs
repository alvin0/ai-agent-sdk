//! Run an isolated executor with an explicit set of application-granted child tools.
//! Enable `code-mode-quickjs` for `QuickJsCodeExecutor`. Building the engine requires a C compiler.
//! No executor is installed by default.
mod agent;
#[cfg(feature = "code-mode-quickjs")]
mod quickjs;
pub use crate::agent::ProgramHost;
pub use crate::core::agent_loop::program_constants::{MAX_PROGRAM_CALLS, NESTED_TOOL_ERROR_CODES};
pub use crate::core::code_mode::{
    CallStyle, ChildAccess, CodeModeBridge, CodeModeError, CodeModeExecutor, CodeModeLimits, CodeModeRequest,
    CodeModeRunResult, DEFAULT_TOOL_NAME, DroppedLogs, NestedLoadResult, NestedSchema, NestedToolResult,
    ProgramExposure, ProgramInvocation, ProgramOutput, ProgramScope, ProgramSelector, ProgramTool, Provenance,
    RetainRefused, SchemaKind, ToolUsage, UsageKey, WaitSubscription, normalize_code, render_code_mode_types,
};
use crate::{Tool, core::code_mode::ProgramGrant};
pub(crate) use agent::Invocation;
pub use agent::{ActionFusion, AgentProgram};
#[cfg(feature = "code-mode-quickjs")]
pub use quickjs::{QuickJsCodeExecutor, QuickJsMode, QuickJsWorkerEvent};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// An executor and its immutable program grants. No child is admitted by default.
pub struct CodeModeTool<E> {
    executor: E,
    grant: ProgramGrant,
}

/// Capture a private program catalog. Tools must be explicitly allowed to run without approval.
pub struct CodeModeBuilder<E> {
    executor: E,
    tools: Vec<(Arc<dyn Tool>, ChildAccess)>,
    maximum: u16,
    limits: CodeModeLimits,
    prelude: Option<String>,
}

impl<E: CodeModeExecutor> CodeModeTool<E> {
    /// Diagnostic identifier of this executor. Defaults to "custom".
    pub fn id(&self) -> &str {
        self.executor.id()
    }
    /// Release the executor. Never called implicitly on session close.
    pub async fn close(&self) -> Result<(), CodeModeError> {
        self.executor.close().await
    }

    /// Configure a maximum of 1–1,000 child attempts per program.
    pub fn builder(executor: E, maximum: u16) -> CodeModeBuilder<E> {
        CodeModeBuilder {
            executor,
            tools: Vec::new(),
            maximum,
            limits: CodeModeLimits::default(),
            prelude: None,
        }
    }
    /// Run one program, stopping at the wall deadline or when the caller cancels.
    pub async fn run(&self, invocation: ProgramInvocation) -> Result<ProgramOutput, CodeModeError> {
        let mut seed = [0; 16];
        getrandom::fill(&mut seed).map_err(|_| CodeModeError::new("PROGRAM_CLOSED", "cannot create program seed"))?;
        let deadline = Duration::from_millis(self.grant.limits().wall_ms.into());
        let signal = invocation.signal.clone();
        let work = self.grant.execute(
            invocation,
            &self.executor,
            (u128::from_le_bytes(seed).to_string(), &now),
        );
        tokio::select! {
            biased;
            _=signal.cancelled()=>Err(crate::core::code_mode::cancelled()),
            _=tokio::time::sleep(deadline)=>Err(CodeModeError::new("PROGRAM_DEADLINE","program deadline exceeded")),
            output=work=>output,
        }
    }
}

pub(crate) fn now() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

impl<E: CodeModeExecutor> CodeModeBuilder<E> {
    /// Replace the execution limits. Defaults to the SDK limits.
    pub fn limits(mut self, limits: CodeModeLimits) -> Self {
        self.limits = limits;
        self
    }
    /// Set a prelude for the guest. None by default.
    pub fn prelude(mut self, source: impl Into<String>) -> Self {
        self.prelude = Some(source.into());
        self
    }
    /// Add a child with explicit authorization. Select Unconditional only for a
    /// child that needs no session review, approval, permissions or other policy checks.
    pub fn grant(mut self, tool: impl Tool + 'static, access: ChildAccess) -> Self {
        self.tools.push((Arc::new(tool), access));
        self
    }
    /// Check the limits, grants and catalog before accepting a program.
    pub fn build(self) -> Result<CodeModeTool<E>, CodeModeError> {
        let grant = ProgramGrant::compile(self.tools, self.maximum, self.limits, self.prelude)?;
        Ok(CodeModeTool {
            executor: self.executor,
            grant,
        })
    }
}
