//! Match direct-turn callbacks with their operation identifiers across packets.
use super::{
    EndRunOperationInput, Error, Event, ModelRequest, OperationStatus, Packet, RequestTemplate, RunAccountingPort,
    RunInput, StartRunOperationInput,
};
use crate::run_engine::{Effect, TerminalHook, host_plan::accounting::AccountHook};
use std::sync::Arc;

/// Per-reader bookkeeping. There is no global mutable ledger.
pub struct CallerOperations {
    port: Arc<dyn RunAccountingPort>,
    model: String,
    turn: Option<String>,
    hook: Option<String>,
    checkpoint: bool,
    deep: bool,
    checked: bool,
}

impl RequestTemplate {
    /// Open the application's own accounting scope. Unconfigured runs have no scope.
    pub fn caller_operations(&self, port: Arc<dyn RunAccountingPort>) -> CallerOperations {
        CallerOperations {
            port,
            model: self.model().into(),
            turn: None,
            hook: None,
            checkpoint: false,
            deep: self.definition.mode != super::controls::AgentMode::Basic,
            checked: false,
        }
    }
}

impl CallerOperations {
    /// Apply supplied identities without replacing the host's own span or timestamps.
    pub fn prepare(&self, input: &mut RunInput) {
        if let Some(id) = self.port.run_id() {
            input.run_id = id.into();
        }
        if let Some(id) = self
            .port
            .model_invocation()
            .trace_id
            .as_deref()
            .or_else(|| self.port.trace_id())
        {
            input.trace_id = id.into();
        }
        input.stream = true;
    }

    /// Apply provider defaults before the request is dispatched.
    pub fn configure(port: &dyn RunAccountingPort, request: &mut ModelRequest) {
        let mut invocation = port.model_invocation();
        if let Some(options) = &invocation.provider_options {
            request.provider_options = Some(options.clone());
        } else {
            invocation.provider_options = request.provider_options.clone();
        }
        request.invocation = Some(Arc::new(invocation));
    }

    fn begin(&mut self, name: &'static str) {
        self.hook = Some(self.port.start_operation(StartRunOperationInput::Hook { name }));
    }

    fn finished_hook(&mut self, error: Option<&Error>) {
        if std::mem::take(&mut self.checkpoint) {
            self.begin("checkpoint");
        }
        if let Some(id) = self.hook.take() {
            self.port.end_operation(id, EndRunOperationInput::operation(error));
        }
    }

    /// Close completed operations before publishing subsequent callbacks.
    pub fn publish(&mut self, packet: &Packet) {
        let end = packet.end.as_ref();
        let error = end.and_then(|end| end.result.as_ref().err());
        let failed = matches!(error, Some(Error::HookHandler { .. } | Error::Hook { .. }));
        self.finished_hook(AccountHook::hook_result(error, failed));
        for event in &packet.events {
            if let Event::TurnStart { turn } = event {
                self.checked = false;
                self.turn = Some(self.port.start_operation(StartRunOperationInput::Turn {
                    turn: *turn,
                    model: self.model.clone(),
                }));
            }
        }
        if let Some(end) = end {
            if let Some(name) = AccountHook::complete(self.deep, self.checked) {
                self.begin(name);
                self.finished_hook(None);
            }
            if let Some(id) = self.turn.take() {
                let mut result = EndRunOperationInput::operation(error);
                result.steps = Some(end.report.steps);
                result.tool_calls = Some(end.report.tool_calls);
                result.reason = end.result.as_ref().ok().map(|reply| &reply.reason);
                self.port.end_operation(id, result);
            }
        }
        if let Some(effect) = packet.effects.first() {
            let next = AccountHook::from(effect);
            self.checked |= next.checks();
            match next {
                AccountHook::Open(name) => self.begin(name),
                AccountHook::AfterCheckpoint => self.checkpoint = true,
                AccountHook::None => {}
            }
        }
    }

    /// Close interrupted operations, if any. Safe to call after a terminal packet.
    pub fn interrupt(&mut self, error: &Error) {
        self.finished_hook(Some(error));
        if let Some(id) = self.turn.take() {
            self.port
                .end_operation(id, EndRunOperationInput::operation(Some(error)));
        }
    }
}

impl<'a> EndRunOperationInput<'a> {
    fn operation(error: Option<&'a Error>) -> Self {
        let aborted = matches!(error, Some(Error::Cancelled { .. }));
        Self {
            status: OperationStatus::turn_failure(error.is_some(), aborted),
            error,
            reason: None,
            steps: None,
            tool_calls: None,
        }
    }
}

impl From<&Effect> for AccountHook {
    fn from(effect: &Effect) -> Self {
        let mut terminal = None;
        let name = match effect {
            Effect::BeforeStep { .. } => "beforeStep",
            Effect::CheckpointModel { .. } => "checkpointModel",
            Effect::CheckpointTool { .. } => "checkpointTool",
            Effect::RequestError { .. } => "requestError",
            Effect::AfterToolBatch { .. } => "afterToolBatch",
            Effect::TerminalHook { hook, .. } => {
                terminal = Some(match hook {
                    TerminalHook::BeforeCompletion => "beforeCompletion",
                    TerminalHook::OnTurnEnd => "onTurnEnd",
                });
                "terminalHook"
            }
            _ => return Self::None,
        };
        Self::select(name, terminal)
    }
}

/// An in-flight approval uses its tool call ID even when several brokers overlap.
pub struct ApprovalOperation {
    port: Arc<dyn RunAccountingPort>,
    id: Option<String>,
}

impl ApprovalOperation {
    /// Capture identifiers before moving the request to the broker. Start the wait after invoking it.
    pub fn prepare(port: Arc<dyn RunAccountingPort>, approval: &super::Approval) -> impl FnOnce() -> Self + use<> {
        let input = StartRunOperationInput::Approval {
            tool_call_id: approval.call.context.call_id.clone(),
            tool_name: approval.call.tool_name.clone(),
        };
        move || {
            let id = port.start_operation(input);
            Self { port, id: Some(id) }
        }
    }

    /// Closing the prompt counts as success even when the answer denies execution.
    pub fn finish(mut self, result: &Result<super::ApprovalAnswer, Error>) {
        if let Some(id) = self.id.take() {
            let mut input = EndRunOperationInput::operation(result.as_ref().err());
            input.status = OperationStatus::approval(
                result.is_err(),
                matches!(result, Ok(super::ApprovalAnswer::Abort(_))),
                input.status == OperationStatus::Aborted,
            );
            self.port.end_operation(id, input);
        }
    }
}

impl Drop for ApprovalOperation {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            let mut reply = EndRunOperationInput::operation(None);
            reply.status = OperationStatus::Aborted;
            self.port.end_operation(id, reply);
        }
    }
}
