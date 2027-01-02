//! One borrowed capability, backed either by the standalone port or by an active turn.
use super::{
    CodeModeError, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, NestedLoadResult, NestedToolResult,
    ProgramInvocation, ProgramOutput, ProgramPolicy, ProgramTool, Result, Standalone, ToolUsage,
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

impl ChildCall {
    /// Refusal when the executor abandons a poll and requests a second child before settlement.
    pub fn busy() -> CodeModeError {
        let (code, message) = crate::run_engine::program::CALL_IN_FLIGHT;
        CodeModeError::new(code, message)
    }
}

/// Transport to the session that owns the parent tool.
pub trait ChildPort: Send {
    /// Subscribe to child waits through this port. Disabled by default.
    fn waits(&self) -> Option<super::ProgramWaitEvents> {
        None
    }

    /// Dispatch once and wait for the child policy to settle.
    fn send(&mut self, call: ChildCall) -> Pin<Box<dyn Future<Output = Result<NestedToolResult>> + Send + '_>>;
    /// Active-time deadline, paused by human waits. Unbounded for unsupervised ports.
    fn deadline(&self) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(std::future::pending())
    }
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
    pub(super) fn bridge(self, port: &mut dyn ChildPort) -> CodeModeBridge<'_> {
        CodeModeBridge {
            target: Target::Session(self, port),
            usage: Vec::new(),
        }
    }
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
            waits: port.waits(),
            code: invocation.code,
            signal: invocation.signal,
            limits: policy.limits(),
            prelude: policy.prelude.clone(),
            catalog: self.catalog.clone(),
        };
        let deadline = port.deadline();
        let mut bridge = self.bridge(port);
        let result = {
            use futures_util::future::{Either, select};
            let task = std::pin::pin!(executor.execute(request, &mut bridge));
            match select(deadline, task).await {
                Either::Left(_) => CodeModeRunResult::error(crate::code_mode::quickjs::deadline(
                    &policy.limits().wall_ms.to_string(),
                )),
                Either::Right((result, _)) => result,
            }
        };
        crate::code_mode::contract::complete(result, policy.limits(), &bridge.usage, policy.result_only)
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
    /// Subscribe to waits on the active port. Standalone calls do not have an approval broker.
    pub fn on_wait(&self, listener: impl Fn(bool) + Send + Sync + 'static) -> Option<super::WaitSubscription> {
        if let Target::Session(_, port) = &self.target {
            return port.waits().map(|events| events.listen(listener));
        }
        None
    }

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
        // An executor may return after admission but before polling the response.
        // Such a call counts as used and has no observed failure.
        let known = match &self.target {
            Target::Standalone(host) => host.children.contains_key(name),
            Target::Session(start, _) => start.catalog.iter().any(|tool| tool.name() == name),
        };
        let row = crate::code_mode::contract::record(&mut self.usage, known.then_some(name))?;
        let result = match &mut self.target {
            Target::Standalone(host) => host.request(name, args, retain).await,
            Target::Session(start, port) => {
                port.send(ChildCall {
                    owner: start.owner,
                    name: name.into(),
                    args,
                    retain,
                })
                .await
            }
        };
        row.failed = row.failed.saturating_add(u64::from(result.is_err()));
        result
    }

    /// Discard this program's retained value. Returns false for unknown, foreign or already released handles.
    pub fn release(&mut self, handle: &str) -> bool {
        match &mut self.target {
            Target::Standalone(host) => {
                host.sources.remove(handle);
                host.store.release(handle, super::ToolId(0))
            }
            Target::Session(start, _) => start.results.release(handle),
        }
    }

    /// Read a retained value. Standalone handles expire with the invocation, agent handles with the turn.
    pub fn load(&mut self, handle: &str) -> Result<NestedLoadResult> {
        match &mut self.target {
            Target::Standalone(host) => host.load(handle),
            Target::Session(start, port) => start.results.load(handle, port.now()),
        }
    }
}
