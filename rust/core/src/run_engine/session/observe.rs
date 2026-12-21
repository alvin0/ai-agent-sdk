//! Pause a session publication while a user observation wave is outstanding.
mod compaction;
pub(super) mod program;

use super::{JsonSession, Stamp, publication::Publication, response};
use crate::run_engine::{
    Completion, Effect, Fault, Step,
    event_queue::Delivery,
    observation::{
        Action, Config, LeaseReceipt, Observation, ProviderContext, SpanHandle,
        wave::{Replies, Wave},
    },
    report::{ModelRecord, Status},
    wire::WireFault,
};
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Start {
    observer: Config,
    agent_id: String,
    conversation_id: String,
}

pub(super) struct Run {
    observer: Observation,
    wave: Wave,
    initial: StartNames,
    paused: Option<Pending>,
    compaction: Option<compaction::Pending>,
    program: Option<program::Pending>,
}

struct StartNames {
    agent_id: String,
    conversation_id: String,
}

struct Pending {
    step: Step,
    stamp: Stamp,
    opening: bool,
    prior: Delivery,
}

pub(super) fn observation_fault(fault: crate::run_engine::observation::Fault) -> WireFault {
    WireFault::Run(fault.run_fault())
}

impl Run {
    pub(super) fn new(start: Start, run_id: &str, trace_id: &str, stamp: &Stamp) -> Self {
        Self {
            observer: Observation::new(
                start.observer,
                (run_id.to_owned(), trace_id.to_owned()),
                stamp.monotonic_ms,
            ),
            wave: Wave::default(),
            initial: StartNames {
                agent_id: start.agent_id,
                conversation_id: start.conversation_id,
            },
            paused: None,
            compaction: None,
            program: None,
        }
    }

    pub(super) fn settled_hook(&self, replies: &[Completion]) -> Option<Status> {
        self.wave.settled_hook(replies)
    }

    pub(super) fn finish_memory_store(&mut self, status: Status, diagnostic: Option<serde_json::Value>) {
        self.wave.finish_memory_store(status, diagnostic);
    }

    pub(super) fn finish_hook(&mut self, status: Status) {
        self.wave.finish_hook(status);
    }

    pub(super) fn paused(&self) -> bool {
        self.paused.is_some()
    }

    pub(super) fn delivery(&self) -> crate::run_engine::report::Delivery {
        self.observer.report()
    }

    pub(super) fn audit_failed(&self) -> bool {
        self.observer.audit_failed()
    }

    pub(super) fn receive_model(
        &mut self,
        receipt: LeaseReceipt,
        report: Option<&ModelRecord>,
    ) -> Result<(), WireFault> {
        self.observer
            .receive_provider(receipt, report.map(|model| &model.delivery))
            .map_err(observation_fault)
    }

    pub(super) fn merge_maintenance_model(&mut self, report: &ModelRecord) {
        self.observer.merge_provider_evidence(&report.delivery);
    }

    fn admit_turn(&mut self, step: &Step, run: &crate::run_engine::AgentRun) {
        if step
            .events
            .iter()
            .any(|event| matches!(event, crate::run_engine::Event::TurnStart { .. }))
        {
            self.wave
                .admit_turn(run.config.turn, &run.config.model, run.memory_operations.total() > 0);
        }
    }

    fn provider(&mut self) -> Result<ProviderContext, WireFault> {
        let root = self.wave.root().ok_or(WireFault::Run(Fault::CompletionKind))?;
        self.observer.provider_context(root).map_err(observation_fault)
    }
}

pub(super) fn open_for_start(input: &mut super::Start, report_trace_id: &str) -> Option<Box<Run>> {
    input
        .observation
        .take()
        .map(|observation| Box::new(Run::new(observation, &input.run_id, report_trace_id, &input.stamp)))
}

impl JsonSession {
    pub(super) fn observed_publish<T>(
        &mut self,
        mut step: Step,
        (stamp, opening, prior): (Stamp, bool, Delivery),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        if active.observation.as_deref().is_some_and(Run::paused) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        self.prepare_terminal_history(&mut step)?;
        if self.memory_binding.is_some() && step.done.is_some() {
            self.defer_memory_commit(&mut step)?;
        }
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if active.observation.is_none() {
            return self.publish(step, (stamp, opening, prior), emit);
        }
        let terminal = step
            .done
            .as_ref()
            .map(|outcome| response::terminal_observation(active, outcome));
        let run = active
            .observation
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionKind))?;
        run.admit_turn(&step, &active.run);
        let render = active.run.session_operations.then_some(active.run.steps);
        let actions = if opening {
            run.wave
                .observe_tool_batch_hook(active.run.config.hooks.after_tool_batch);
            let actions = run
                .wave
                .open(
                    (&mut run.observer, &stamp),
                    (&run.initial.agent_id, &run.initial.conversation_id),
                    active.run.config.max_turns,
                )
                .map_err(observation_fault)?;
            run.wave.enqueue_step(&step, render);
            Ok(actions)
        } else {
            run.wave.enqueue_step(&step, render);
            if let Some((status, data)) = terminal
                && let Some(outcome) = step.done.as_ref()
            {
                run.wave.finish(outcome, status, data);
            }
            run.wave.advance(&mut run.observer, &stamp)
        }
        .map_err(observation_fault)?;
        self.emit_after_observation(
            Pending {
                step,
                stamp,
                opening,
                prior,
            },
            (actions, Vec::new()),
            emit,
        )
    }

    pub(super) fn resume_observation<T>(
        &mut self,
        replies: Replies,
        stamp: Stamp,
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let run = active
            .observation
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionKind))?;
        if run.paused.is_none() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (actions, forget) = run
            .wave
            .receive(&mut run.observer, replies, &stamp)
            .map_err(observation_fault)?;
        let pending = run.paused.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(root) = run.wave.root()
            && let Ok(correlation) = run.observer.correlation(root)
        {
            correlation.trace_id().clone_into(&mut active.report_trace_id);
        }
        self.emit_after_observation(pending, (actions, forget), emit)
    }

    fn emit_after_observation<T>(
        &mut self,
        pending: Pending,
        (actions, forget): (Vec<Action>, Vec<SpanHandle>),
        emit: impl FnOnce(Publication<'_>) -> Result<T, WireFault>,
    ) -> Result<T, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let run = active
            .observation
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionKind))?;
        if actions.is_empty() {
            let Pending {
                step,
                stamp,
                opening,
                prior,
            } = pending;
            let provider = step
                .effects
                .iter()
                .any(|effect| matches!(effect, Effect::Model { .. } | Effect::DispatchModel { .. }))
                .then(|| run.provider())
                .transpose()?;
            let audit_failed = run.audit_failed();
            let root_correlation = if opening {
                run.wave
                    .root()
                    .and_then(|root| run.observer.correlation(root).ok())
                    .cloned()
            } else {
                None
            };
            return self.publish(step, (stamp, opening, prior), |packet| {
                emit(
                    packet
                        .with_observation(Vec::new(), forget, provider)
                        .with_root_correlation(root_correlation)
                        .with_audit_failure(audit_failed),
                )
            });
        }
        run.paused = Some(pending);
        let opening = run.wave.opening();
        let trace_id = self
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::Finished))?
            .report_trace_id
            .as_str();
        emit(self.observation_wave(actions, forget, (opening, trace_id)))
    }
}

pub(super) fn fields(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(data) => data,
        _ => Map::new(),
    }
}

impl super::Active {
    pub(super) fn receive_observed_model(
        &mut self,
        receipt: Option<LeaseReceipt>,
        report: Option<&ModelRecord>,
    ) -> Result<(), WireFault> {
        match (self.observation.as_mut(), receipt) {
            (Some(run), Some(receipt)) => run.receive_model(receipt, report),
            (None, Some(_)) => Err(WireFault::Run(Fault::CompletionKind)),
            (_, None) => Ok(()),
        }
    }
}
