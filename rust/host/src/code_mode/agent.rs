//! Host-owned executor. Selection, validation, usage and output belong to the program capability.
use super::{CodeModeBuilder, CodeModeError, CodeModeExecutor, ProgramInvocation, ProgramOutput};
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
    /// Grant named agent tools, including request_user_input when enabled.
    /// No other tools are granted. Standalone grants cannot be mixed into this form.
    pub fn for_agent(self, names: impl IntoIterator<Item = impl Into<String>>) -> Result<AgentProgram> {
        if !self.tools.is_empty() {
            return Err(CodeModeError::new(
                "INVALID_GRANT",
                "use named agent tools or standalone grants",
            ));
        }
        let policy = ProgramPolicy::new(names, self.maximum, self.limits, self.prelude)?;
        Ok(AgentProgram {
            policy,
            executor: Arc::new(self.executor),
        })
    }
}

impl AgentProgram {
    pub(crate) fn run<'a>(
        &'a self,
        start: ProgramStart,
        input: ProgramInvocation,
        port: &'a mut dyn ChildPort,
    ) -> Output<'a> {
        self.executor.start(start, (&self.policy, input), port)
    }
}
