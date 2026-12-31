//! Host-owned executor. Selection, validation, usage and output belong to the program capability.
use super::{
    CodeModeBuilder, CodeModeError, CodeModeExecutor, ProgramExposure, ProgramInvocation, ProgramOutput,
    ProgramSelector,
};
use crate::core::code_mode::{ChildPort, ProgramPolicy, ProgramStart};
use std::{pin::Pin, sync::Arc};

pub(crate) type Result<T> = std::result::Result<T, CodeModeError>;
type Output<'a> = Pin<Box<dyn Future<Output = Result<ProgramOutput>> + Send + 'a>>;

trait Execute: Send + Sync {
    fn start<'a>(
        &'a self,
        start: ProgramStart,
        policy: (&'a ProgramPolicy, ProgramInvocation),
        port: &'a mut dyn ChildPort,
    ) -> Output<'a>;
}

impl<E: CodeModeExecutor> Execute for E {
    fn start<'a>(
        &'a self,
        start: ProgramStart,
        policy: (&'a ProgramPolicy, ProgramInvocation),
        port: &'a mut dyn ChildPort,
    ) -> Output<'a> {
        Box::pin(start.execute(self, policy, port))
    }
}

/// An exclusive code-mode tool that executes inside the active agent turn.
/// Each session resolves its own grants and applies the caller's approvals, hooks and tool budget.
#[derive(Clone)]
pub struct AgentProgram {
    pub(crate) policy: ProgramPolicy,
    executor: Arc<dyn Execute>,
}

impl<E: CodeModeExecutor + 'static> CodeModeBuilder<E> {
    /// Use this executor for code mode. All eligible agent tools are code-only by default.
    /// Narrow the selection with AgentProgram::allow, or disable it per session.
    pub fn code_mode(self) -> Result<AgentProgram> {
        let mut program = self.for_agent(std::iter::empty::<String>())?;
        program.policy = program.policy.code_mode();
        Ok(program)
    }

    /// Configure the MCP-facing program named code. By default it returns only the submitted result.
    pub fn for_mcp(self, names: impl IntoIterator<Item = impl Into<String>>) -> Result<AgentProgram> {
        let mut program = self.for_agent(names)?;
        program.policy = program.policy.mcp();
        Ok(program)
    }

    /// Grant named agent tools, including request_user_input when enabled.
    /// No other tools are granted. Standalone grants cannot be mixed into this form.
    pub fn for_agent(self, names: impl IntoIterator<Item = impl Into<String>>) -> Result<AgentProgram> {
        if !self.tools.is_empty() {
            return Err(CodeModeError::new(
                "INVALID_GRANT",
                "use named agent tools or standalone grants",
            ));
        }
        let policy =
            ProgramPolicy::new(names, self.maximum, self.limits, self.prelude)?.call_style(self.executor.call_style());
        Ok(AgentProgram {
            policy,
            executor: Arc::new(self.executor),
        })
    }
}

impl AgentProgram {
    /// Set the model-facing tool name. Defaults to run_code.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.policy = self.policy.named(name);
        self
    }

    /// Replace the standard code tool description.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.policy = self.policy.description(description);
        self
    }

    /// Include declarations for granted tools in the prompt. Enabled by default.
    pub fn types(mut self, enabled: bool) -> Self {
        self.policy = self.policy.types(enabled);
        self
    }

    /// Describe synchronous calls for a direct executor. The default style uses await.
    pub fn call_style(mut self, style: super::CallStyle) -> Self {
        self.policy = self.policy.call_style(style);
        self
    }

    /// Select named tools or catalog sources. This replaces the original selection.
    pub fn allow(mut self, entries: impl IntoIterator<Item = impl Into<ProgramSelector>>) -> Self {
        self.policy = self.policy.allow(entries);
        self
    }

    /// Configure model visibility. Defaults to code-only for code mode and both for explicit grants.
    pub fn exposure(mut self, exposure: ProgramExposure) -> Self {
        self.policy = self.policy.exposure(exposure);
        self
    }

    pub(crate) fn bind(executors: Arc<[Self]>, policies: &[ProgramPolicy]) -> Arc<[Self]> {
        if executors.is_empty() {
            return executors;
        }
        policies
            .iter()
            .filter_map(|policy| {
                let program = executors.iter().find(|entry| entry.policy.name() == policy.name())?;
                Some(Self {
                    policy: policy.clone(),
                    executor: Arc::clone(&program.executor),
                })
            })
            .collect()
    }

    pub(crate) fn run<'a>(
        &'a self,
        start: ProgramStart,
        input: ProgramInvocation,
        port: &'a mut dyn ChildPort,
    ) -> Output<'a> {
        self.executor.start(start, (&self.policy, input), port)
    }
}
