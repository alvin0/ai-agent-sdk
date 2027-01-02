//! Take the replies of one step from the host and publish the next step.
use super::*;

impl AgentRun {
    pub fn start(&mut self) -> Result<Step, Fault> {
        if !matches!(self.phase, Phase::Ready) {
            return Err(Fault::AlreadyStarted);
        }
        let mut step = Step::default();
        self.deliver_activations(&mut step);
        self.open_turn(&mut step)?;
        self.publish_with_notices(step)
    }

    pub fn resume(&mut self, completions: Vec<Completion>) -> Result<Step, Fault> {
        self.validate(&completions)?;
        let mut step = Step::default();
        self.deliver_activations(&mut step);
        if self.programs.is_some() {
            self.deliver_child_hooks(&mut step)?;
        }
        let aborted = self.told.cut_off.is_some();
        if aborted && matches!(self.phase, Phase::BeforeStep(_)) && self.injected.setup.is_some() {
            self.finish_interrupted_setup(&mut step)?;
            return self.publish_aborted(step);
        }
        if self.end_on_failure(&mut step, &completions)? {
            return self.publish_with_notices(step);
        }
        let (status, code) = match completions.as_slice() {
            [
                Completion::CheckpointModel {
                    failure: Some(_),
                    diagnostic,
                    ..
                }
                | Completion::ToolCheckpoint {
                    failure: Some(_),
                    diagnostic,
                    ..
                },
            ] => (
                report::Status::Error,
                diagnostic.as_ref().and_then(FailureDiagnostic::code),
            ),
            [Completion::ContextResolved { reply, .. }] => (reply.status(), reply.code()),
            _ => (report::Status::Success, None),
        };
        self.record_hook(status, code);
        match self.phase {
            Phase::Tools(_) if matches!(completions.as_slice(), [Completion::ModelCatalogCaptured { .. }]) => {
                self.batch_loaded(&mut step, completions)?
            }
            Phase::Tools(_) => self.tools(&mut step, completions)?,
            Phase::ScheduledTools(_) => self.continue_tools(&mut step, completions)?,
            _ => {
                let reply = completions.into_iter().next().ok_or(Fault::CompletionCount)?;
                self.resume_single(&mut step, reply)?;
            }
        }
        if aborted {
            // The callbacks of cancelled calls heard of the abort first.
            return self.publish_aborted(step);
        }
        self.publish_with_notices(step)
    }

    fn resume_single(&mut self, step: &mut Step, reply: Completion) -> Result<(), Fault> {
        match (&self.phase, reply) {
            (Phase::ModelInput(_), Completion::ModelInputResolved { model, modalities, .. }) => {
                self.model_input_resolved(step, model, modalities)
            }
            (Phase::Context, Completion::ContextResolved { id, reply }) => self.accept_context(step, (id, reply)),
            (Phase::ProgramContextCatalog, Completion::ModelCatalogCaptured { id, snapshot }) => {
                self.context_catalog(step, (id, snapshot))
            }
            (Phase::ProgramContexts { .. }, Completion::ProgramContextsResolved { replies, .. }) => {
                self.program_contexts(step, replies)
            }
            (Phase::CaptureCatalog(_), Completion::ModelCatalogCaptured { id, snapshot }) => {
                self.apply_model_catalog(step, id, snapshot)
            }
            (Phase::ModelCheckpoint(_), Completion::CheckpointModel { id, failure, .. }) => {
                self.resolve_model_checkpoint(step, id, failure)
            }
            (Phase::Notifying(_), Completion::LifecycleAdmission { reply, .. }) => self.accept_notice(step, reply),
            (Phase::LifecycleStop(_), Completion::LifecycleAdmission { reply, .. }) => {
                self.lifecycle_stop_receipt(step, reply)
            }
            (Phase::InspectPrompt(_), Completion::LifecycleAdmission { reply, .. }) => {
                self.finish_prompt_wave(step, reply)
            }
            (Phase::BeforeStep(_), Completion::StepDecision { decision, events, .. }) => {
                self.record_maintenance(step, events);
                self.before_step(step, decision)
            }
            (Phase::Maintaining(_), Completion::MaintenanceComplete { failed, .. }) => {
                self.finish_maintenance(step, failed)
            }
            (_, response) => self.resume_response(step, response),
        }
    }

    fn resume_response(&mut self, step: &mut Step, response: Completion) -> Result<(), Fault> {
        match (&self.phase, response) {
            (
                Phase::Model(_),
                Completion::Model {
                    chunks,
                    eof,
                    sizes,
                    wait,
                    ..
                },
            ) => self.model(step, (chunks, sizes), (eof, wait)),
            (Phase::Model(_), Completion::ModelClosed { close, .. }) => self.model_closed(step, close),
            (Phase::ValidateOutput(_), Completion::OutputValidated { valid, .. }) => self.output_validated(step, valid),
            (Phase::FinalPrompt(_), Completion::FinalPrompted { message, .. }) => {
                self.accept_final_prompt(step, message)
            }
            (Phase::FinalConfirmed(_), Completion::FinalConfirmed { confirmed, .. }) => {
                self.accept_confirmation(step, confirmed)
            }
            (
                Phase::RequestRetry(_),
                Completion::RetryDecision {
                    decision,
                    failure,
                    events,
                    ..
                },
            ) => {
                self.record_maintenance(step, events);
                self.retry_request(step, decision, failure)
            }
            (Phase::AfterToolBatch(_), Completion::HookComplete { hook, .. }) => self.after_tool_hook(step, hook),
            (Phase::Listening(_), Completion::Listened { .. }) => self.listened(step),
            (Phase::TerminalGate(_), Completion::TerminalDecision { decision, text, .. }) => {
                self.terminal_decision(step, decision, text)
            }
            _ => Err(Fault::CompletionKind),
        }
    }

    pub(super) fn record_maintenance(&self, step: &mut Step, events: Vec<protocol::Maintenance>) {
        if self.config.emit_events {
            step.maintenance = events;
        }
    }

    pub(super) fn validate(&self, completions: &[Completion]) -> Result<(), Fault> {
        if matches!(self.phase, Phase::Finished) {
            return Err(Fault::Finished);
        }
        if self.pending.len() != completions.len() || completions.is_empty() {
            return Err(Fault::CompletionCount);
        }
        for (effect, reply) in self.pending.iter().zip(completions) {
            if effect.id() != reply.id() {
                return Err(Fault::CompletionOrder);
            }
            if !effect.accepts(reply) {
                return Err(Fault::CompletionKind);
            }
        }
        Ok(())
    }

    pub(super) fn publish(&mut self, step: Step) -> Step {
        self.pending = step.effects.iter().map(Pending::from_effect).collect();
        step
    }

    pub(super) fn next_id(&mut self) -> Result<EffectId, Fault> {
        let id = EffectId(self.next_id);
        self.next_id = self.next_id.checked_add(1).ok_or(Fault::IdExhausted)?;
        Ok(id)
    }
}
