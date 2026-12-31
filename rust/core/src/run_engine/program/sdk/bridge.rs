//! One borrowed capability, backed either by the standalone port or by an active turn.
use super::{
    CodeModeError, CodeModeExecutor, CodeModeRequest, NestedLoadResult, NestedToolResult, ProgramInvocation,
    ProgramOutput, ProgramPolicy, ProgramTool, Result, Standalone, ToolUsage,
};
use crate::run_engine::{EffectId, program::StoredResults};
use serde_json::Value;
use std::{future::Future, pin::Pin};

/// An executor's single request. The program identity is assigned by the run.
pub struct ChildCall {
    pub(in crate::run_engine) owner: EffectId,
    pub(in crate::run_engine) name: String,
    pub(in crate::run_engine) args: Value,
    pub(in crate::run_engine) retain: bool,
}

/// Transport to the session that owns the parent tool.
pub trait ChildPort: Send {
    /// Dispatch once and wait for the child policy to settle.
    fn send(&mut self, call: ChildCall) -> Pin<Box<dyn Future<Output = Result<NestedToolResult>> + Send + '_>>;
    /// Current epoch milliseconds for retention checks.
    fn now(&self) -> u64;
}

/// A single-use grant captured when the scheduler starts the parent.
pub struct ProgramStart {
    pub(in crate::run_engine) owner: EffectId,
    pub(in crate::run_engine) catalog: Vec<ProgramTool>,
    pub(in crate::run_engine) results: StoredResults,
}

impl ProgramStart {
    /// Execute against the active turn. Only the granted descriptors are visible to the guest.
    pub async fn execute(
        self,
        executor: &impl CodeModeExecutor,
        program: (&ProgramPolicy, ProgramInvocation),
        port: &mut dyn ChildPort,
    ) -> Result<ProgramOutput> {
        let (policy, invocation) = program;
        if invocation.call_id != self.results.parent {
            return Err(CodeModeError::internal());
        }
        let request = CodeModeRequest {
            code: invocation.code,
            signal: invocation.signal,
            limits: policy.limits(),
            prelude: policy.prelude.clone(),
            catalog: self.catalog.clone(),
        };
        let mut bridge = CodeModeBridge {
            target: Target::Session(self, port),
            usage: Vec::new(),
        };
        let result = executor.execute(request, &mut bridge).await;
        crate::code_mode::contract::complete(result, policy.limits(), &bridge.usage)
    }
}

/// A capability borrowed by one executor. Only one child can be in flight.
pub struct CodeModeBridge<'a> {
    target: Target<'a>,
    pub(super) usage: Vec<ToolUsage>,
}

enum Target<'a> {
    Standalone(Box<Standalone<'a>>),
    Session(ProgramStart, &'a mut dyn ChildPort),
}

impl<'a> CodeModeBridge<'a> {
    /// Whether the agent drive supervises the active-time deadline, including human waits.
    pub fn supervised(&self) -> bool {
        matches!(self.target, Target::Session(..))
    }
    pub(super) fn local(program: Standalone<'a>) -> Self {
        Self {
            target: Target::Standalone(Box::new(program)),
            usage: Vec::new(),
        }
    }

    /// Count every request, including failed admission, against this grant.
    pub async fn call(&mut self, name: &str, args: Value, retain: bool) -> Result<NestedToolResult> {
        let (result, known) = match &mut self.target {
            Target::Standalone(host) => (host.request(name, args, retain).await, host.children.contains_key(name)),
            Target::Session(start, port) => {
                let known = start.catalog.iter().any(|tool| tool.name() == name);
                let call = ChildCall {
                    owner: start.owner,
                    name: name.into(),
                    args,
                    retain,
                };
                (port.send(call).await, known)
            }
        };
        crate::code_mode::contract::record(&mut self.usage, known.then_some(name), result.is_err())?;
        result
    }

    /// Read a retained value. Standalone handles expire with the invocation, agent handles with the turn.
    pub fn load(&mut self, handle: &str) -> Result<NestedLoadResult> {
        match &mut self.target {
            Target::Standalone(host) => host.load(handle),
            Target::Session(start, port) => start.results.load(handle, port.now()),
        }
    }
}
