//! Count the hooks of a run. The SDK runs the lifecycle hooks of an application inside hooks of
//! its own, and each of them is an operation of the run.
use super::{
    AgentRun, BrokeOff, FailureDiagnostic, ModelFailure, Pending, Reason, Step,
    observation::hooks::Hook,
    report::{OperationTally, Status},
};

/// Where the run was when the history last took all that it did.
#[derive(Default)]
pub(in crate::run_engine) struct Reached {
    steps: u32,
    begun: Option<(u32, u32)>,
    memory: OperationTally,
}

impl AgentRun {
    pub(super) fn record_hook(&mut self, status: Status, code: Option<&str>) {
        if matches!(
            self.pending.as_slice(),
            [Pending::BeforeStep(_)
                | Pending::AfterToolBatch(_)
                | Pending::RequestError(_)
                | Pending::CheckpointModel(_)
                | Pending::CheckpointTool(..)
                | Pending::Context(_)
                | Pending::TerminalHook(_)]
        ) {
            self.tallies.hooks.record(status);
            if status == Status::Error {
                self.ledger.fail(code);
            }
        }
    }

    /// Count a hook of the SDK itself. It has no callback that the host could run.
    pub(super) fn imply_hook(&mut self, hook: Hook) {
        self.tallies.hooks.record(Status::Success);
        self.told.imply(hook);
    }

    /// The history took all that the run did until here.
    pub(super) fn mark_reached(&mut self) {
        self.tallies.reached = Reached {
            steps: self.steps,
            begun: self.lifecycle.as_ref().and_then(|work| work.begun),
            memory: self.tallies.memory.clone(),
        };
    }

    /// The history refused what came before these hooks, so they never ran.
    pub(super) fn withdraw_hooks(&mut self, step: &mut Step, implied: u32) {
        let Reached { steps, begun, memory } = std::mem::take(&mut self.tallies.reached);
        self.steps = steps;
        self.tallies.memory = memory;
        if let Some(work) = &mut self.lifecycle {
            work.begun = begun;
        }
        for _ in 0..implied {
            self.tallies.hooks.forget_last();
            self.told.withdraw();
        }
        if std::mem::take(&mut step.implicit_before_step) {
            self.tallies.hooks.forget_last();
        }
    }

    /// Whether hooks of the application still run inside a hook of the SDK.
    pub(super) fn runs_lifecycle_hooks(&self) -> bool {
        match &self.phase {
            super::Phase::InspectPrompt(_) | super::Phase::LifecycleStop(_) => true,
            super::Phase::Notifying(pending) => !pending.ended(),
            _ => false,
        }
    }

    /// End the run as a lifecycle hook asked.
    pub(super) fn stop_from_hook(&mut self, step: &mut Step, message: String) {
        let failure = ModelFailure::local(ModelFailure::HOOK_STOP, message);
        let told = FailureDiagnostic::stopped(&failure);
        self.stop_run(step, failure, told);
    }

    /// End the run as a hook asked that heard of a call of a program. The call of the program fails
    /// with this reason, so the error is one of a tool.
    pub(super) fn stop_from_program(&mut self, step: &mut Step, message: String) {
        let failure = ModelFailure::local(ModelFailure::HOOK_STOP, message.clone());
        let code = ModelFailure::HOOK_STOP.into();
        let tool = FailureDiagnostic::of_tool(super::protocol::ToolFailure {
            extra: Default::default(),
            code,
            message,
        });
        let told = tool.caused_by(FailureDiagnostic::stopped(&failure));
        self.stop_run(step, failure, told);
    }

    fn stop_run(&mut self, step: &mut Step, failure: ModelFailure, told: FailureDiagnostic) {
        self.finish(step, Reason::Error { failure });
        if let Some(outcome) = &mut step.done {
            outcome.broke_off = Some(BrokeOff::Thrown(told));
        }
    }

    /// End the run inside a hook of the SDK. That hook counted as a success and now fails.
    pub(super) fn stop_inside_hook(&mut self, step: &mut Step, message: String) {
        let failure = ModelFailure::local(ModelFailure::HOOK_STOP, message.clone());
        let error = FailureDiagnostic::stopped(&failure).data();
        self.fail_implied(Some(ModelFailure::HOOK_STOP), error);
        self.stop_from_hook(step, message);
    }

    /// The last hook counted as a success and now fails.
    pub(super) fn fail_implied(&mut self, code: Option<&str>, error: serde_json::Value) {
        self.tallies.hooks.change_last(Status::Error);
        self.ledger.fail(code);
        self.told.break_around(Status::Error, error);
    }
}
