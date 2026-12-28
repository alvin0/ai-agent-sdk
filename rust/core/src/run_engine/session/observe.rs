//! Pause a session publication while a user observation wave is outstanding.
mod compaction;
pub(super) mod program;
mod resident;

use super::{JsonSession, Stamp, publication::Publication, response};
use crate::run_engine::{
    Completion, Effect, Fault, Step,
    event_queue::Delivery,
    observation::{
        Action, Config, Correlation, LeaseReceipt, Observation, ProviderContext, SpanHandle,
        record::{Ended, Record},
        wave::{Plan, Replies, Wave},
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
    #[serde(default)]
    resident: bool,
    agent_id: String,
    conversation_id: String,
}

pub(super) struct Run {
    observer: Observation,
    records: Option<resident::Records>,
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
            records: start.resident.then(resident::Records::default),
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

    fn open(&mut self, stamp: &Stamp, plan: Plan) -> Result<Vec<Action>, WireFault> {
        let names = (self.initial.agent_id.as_str(), self.initial.conversation_id.as_str());
        self.wave
            .open((&mut self.observer, stamp), names, plan)
            .map_err(observation_fault)
    }

    /// Observe a run that ends before its turn.
    pub(super) fn refuse(
        &mut self,
        (stamp, plan): (&Stamp, Plan),
        (hooks, skills): (Vec<Vec<Record>>, bool),
        ending: (Status, Map<String, Value>),
    ) -> Result<Vec<Action>, WireFault> {
        let opened = self.open(stamp, plan)?;
        self.wave.refuse(hooks, skills, ending);
        Ok(opened)
    }

    /// Observe a compaction that the application asks for.
    pub(super) fn open_manual(&mut self, stamp: &Stamp, plan: Plan, skills: Ended) -> Result<Vec<Action>, WireFault> {
        let opened = self.open(stamp, plan)?;
        self.wave.open_manual(skills);
        Ok(opened)
    }

    pub(super) fn tell(&mut self, hooks: Vec<Vec<Record>>, stamp: &Stamp) -> Result<Vec<Action>, WireFault> {
        self.wave.hear_hooks(hooks);
        self.wave.advance(&mut self.observer, stamp).map_err(observation_fault)
    }

    pub(super) fn end_manual(
        &mut self,
        compaction: Option<Ended>,
        run: (Status, Map<String, Value>),
        stamp: &Stamp,
    ) -> Result<Vec<Action>, WireFault> {
        self.wave.end_manual(compaction, run);
        self.wave.advance(&mut self.observer, stamp).map_err(observation_fault)
    }

    pub(super) fn hear(
        &mut self,
        replies: Replies,
        stamp: &Stamp,
    ) -> Result<(Vec<Action>, Vec<SpanHandle>), WireFault> {
        let next = self
            .wave
            .receive(&mut self.observer, replies, stamp)
            .map_err(observation_fault)?;
        // A callback may report failure before taking its record.
        if let Some(records) = &mut self.records {
            *records = resident::Records::default();
        }
        Ok(next)
    }

    pub(super) fn opening(&self) -> bool {
        self.wave.opening()
    }

    pub(super) fn root_correlation(&self) -> Option<Correlation> {
        let root = self.wave.root()?;
        self.observer.correlation(root).ok().cloned()
    }

    pub(super) fn settled_hook(&self, replies: &[Completion]) -> Option<Ended> {
        self.wave.settled_hook(replies)
    }

    pub(super) fn finish_memory_store(&mut self, status: Status, diagnostic: Option<serde_json::Value>) {
        self.wave.finish_memory_store(status, diagnostic);
    }

    pub(super) fn fail_skills(&mut self, ended: Ended) {
        self.wave.enqueue_skills(ended);
    }

    pub(super) fn finish_hook(&mut self, ended: Ended) {
        self.wave.finish_hook(ended);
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

    pub(super) fn admission(&mut self, run: &mut crate::run_engine::AgentRun, prompts: usize) {
        self.wave.admission(run.told.take_notes(), prompts);
    }

    fn admit_turn(&mut self, step: &Step, run: &crate::run_engine::AgentRun) {
        if step
            .events
            .iter()
            .any(|event| matches!(event, crate::run_engine::Event::TurnStart { .. }))
        {
            self.wave
                .admit_turn(run.config.turn, &run.config.model, run.tallies.memory.total() > 0);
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
            return self.publish(step, (stamp, prior), emit);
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
        // An abort inside the hook in front of the memory leaves the memory unread.
        if step.cut_off_hook {
            run.wave.skip_render(active.run.steps);
        }
        let render = active.run.session_operations.then_some(active.run.steps);
        let mut heard = active.run.told.heard(active.run.runs_lifecycle_hooks());
        let ended = active.runtime_memory.ended_turn();
        heard.stored = ended.map(|outcome| outcome.turn_end(None, outcome.reason.status()));
        let opened = if opening {
            run.wave
                .observe_tool_batch_hook(active.run.config.hooks.after_tool_batch || active.run.lifecycle.is_some());
            let plan = (active.run.config.mode, active.run.config.max_turns);
            Some(run.open(&stamp, plan)?)
        } else {
            None
        };
        run.wave.enqueue_step(&step, render, heard);
        if let Some((status, data)) = terminal
            && let Some(outcome) = step.done.as_ref()
        {
            if active.run.opened.refused_input() {
                run.wave.prepare(active.run.tallies.memory.total() > 0);
            }
            let errors = (outcome, active.host_error.as_ref(), active.run.told.cut_off.as_ref());
            run.wave.finish(errors, status, data);
        }
        let actions = match opened {
            Some(actions) => actions,
            None => run.wave.advance(&mut run.observer, &stamp).map_err(observation_fault)?,
        };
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
        if self.unheard() {
            return self.resume_rejection((replies, stamp), emit);
        }
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let run = active
            .observation
            .as_mut()
            .ok_or(WireFault::Run(Fault::CompletionKind))?;
        if run.paused.is_none() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let (actions, forget) = run.hear(replies, &stamp)?;
        let pending = run.paused.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(correlation) = run.root_correlation() {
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
            let root_correlation = opening.then(|| run.root_correlation()).flatten();
            return self.publish(step, (stamp, prior), |packet| {
                emit(
                    packet
                        .with_observation(Vec::new(), forget, provider)
                        .with_root_correlation(root_correlation)
                        .with_audit_failure(audit_failed),
                )
            });
        }
        let actions = resident::retain(&mut run.records, actions)?;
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

/// What the last event of a run says that had no turn.
pub(super) fn run_end(completed: bool, report: &Value) -> Map<String, Value> {
    fields(serde_json::json!({
        "completed": completed,
        "usage": report["usage"],
        "operationCounts": report["operationCounts"],
        "errorCount": report["errors"].as_array().map_or(0, Vec::len),
    }))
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
