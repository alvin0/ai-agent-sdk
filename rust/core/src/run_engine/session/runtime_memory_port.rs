//! Run the memory effect protocol alongside session admission and final publication.
use super::{
    Active, JsonSession, Stamp,
    runtime_memory::{Binding, Committed, Failure, Load, Loaded, Request, Save, State},
};
use crate::{
    model::Message,
    run_engine::{
        AgentRun, Completion, Effect, EffectId, Fault, ModelFailure, Outcome, Reason, Step, report::Status,
        wire::WireFault,
    },
};
use serde_json::{Value, json};

pub(super) struct Admission {
    pub(super) message: Option<std::sync::Arc<Message>>,
    pub(super) prepares_sources: bool,
    pub(super) tools_disabled: bool,
}

#[derive(Default)]
pub(super) struct Run {
    state: State,
    admission: Option<Admission>,
    terminal: Option<Outcome>,
    pub(super) diagnostics: Vec<Value>,
    pub(super) failure: Option<Failure>,
    pub(super) aborted: bool,
}

impl Run {
    pub(super) fn loading(&self) -> bool {
        self.admission.is_some()
    }

    /// How the turn ended whose memory the run stores.
    pub(super) fn ended_turn(&self) -> Option<&Outcome> {
        self.terminal.as_ref()
    }

    pub(super) fn saving(&self) -> bool {
        self.terminal.is_some()
    }

    pub(super) fn load_effect(
        &mut self,
        run: &mut AgentRun,
        (binding, max_items): (&Binding, usize),
        admission: Admission,
    ) -> Result<Step, WireFault> {
        let id = run.next_id().map_err(WireFault::Run)?;
        self.state.open(id).map_err(WireFault::Run)?;
        self.admission = Some(admission);
        Ok(store_effect(
            id,
            Request::Load {
                binding_id: binding.id.clone(),
                key: binding.key.clone(),
                max_items,
                timeout_ms: binding.timeout_ms,
            },
        ))
    }

    fn record(
        &mut self,
        run: &mut AgentRun,
        result: Option<(Failure, bool)>,
        required: bool,
    ) -> (Status, Option<Value>) {
        let Some((failure, aborted)) = result else {
            run.tallies.memory.record(Status::Success);
            return (Status::Success, None);
        };
        let (code, message) = failure.information();
        let safe = json!({ "type": "AgentSdkError", "code": code, "message": message });
        self.diagnostics.push(safe.clone());
        self.aborted = aborted;
        if required || aborted {
            self.failure = Some(failure);
        }
        let status = if aborted { Status::Aborted } else { Status::Error };
        run.tallies.memory.record(status);
        // An error that ends the run is told with the run.
        (status, self.failure.is_none().then_some(safe))
    }
}

impl JsonSession {
    pub(super) fn memory_receipt(&mut self, receipt: Completion, stamp: &Stamp) -> Result<Step, WireFault> {
        let (id, receipt) = match receipt {
            Completion::MemoryStoreLoaded { id, result } => (id, Receipt::Loaded(result)),
            Completion::MemoryStoreSaved { id, result } => (id, Receipt::Saved(result)),
            _ => return Err(WireFault::Run(Fault::CompletionKind)),
        };
        match receipt {
            Receipt::Loaded(result) => self.receive_memory_load(id, result, stamp),
            Receipt::Saved(result) => self.receive_memory_save(id, result),
        }
    }

    fn receive_memory_load(&mut self, id: EffectId, result: Load, stamp: &Stamp) -> Result<Step, WireFault> {
        let required = self
            .memory_binding
            .as_ref()
            .ok_or(WireFault::Run(Fault::InvalidMemory))?
            .required;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let loaded = active.runtime_memory.state.loaded(id, result).map_err(WireFault::Run)?;
        let failure = match loaded {
            Loaded::Install(snapshot) => {
                let restored = self
                    .memory
                    .as_mut()
                    .ok_or(WireFault::Run(Fault::InvalidMemory))?
                    .write(|memory| memory.install_persisted(*snapshot, &stamp.at).map_err(WireFault::Run));
                if restored.is_err() {
                    active.runtime_memory.state.invalidate();
                    Some((Failure::Load, false))
                } else {
                    None
                }
            }
            Loaded::KeepLocal => None,
            Loaded::Failed { failure, aborted } => Some((failure, aborted)),
        };
        let (status, diagnostic) = active.runtime_memory.record(&mut active.run, failure, required);
        if let Some(observation) = &mut active.observation {
            observation.finish_memory_store(status, diagnostic);
        }
        let mut active = self.active.take().ok_or(WireFault::Run(Fault::Finished))?;
        let next = self.admit_after_store(&mut active, stamp);
        self.active = Some(active);
        next
    }

    fn admit_after_store(&mut self, active: &mut Active, stamp: &Stamp) -> Result<Step, WireFault> {
        let pending = active
            .runtime_memory
            .admission
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if let Some(failure) = active.runtime_memory.failure {
            let mut step = Step::default();
            let reason = if active.runtime_memory.aborted {
                Reason::Aborted
            } else {
                let (code, message) = failure.information();
                Reason::Error {
                    failure: ModelFailure::local(code, message.to_owned()),
                }
            };
            active.run.finish(&mut step, reason);
            return Ok(step);
        }
        self.history = std::mem::take(&mut active.run.history);
        let (step, sources) = self.start_with_sources(
            (&mut active.run, pending.message),
            (pending.prepares_sources, pending.tools_disabled),
            (&active.run_id, stamp),
        )?;
        active.pending_tool_sources = sources;
        active.committed_messages = active.run.history.len();
        Ok(step)
    }

    fn receive_memory_save(&mut self, id: EffectId, result: Save) -> Result<Step, WireFault> {
        let required = self
            .memory_binding
            .as_ref()
            .ok_or(WireFault::Run(Fault::InvalidMemory))?
            .required;
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        let saved = active
            .runtime_memory
            .state
            .committed(id, result)
            .map_err(WireFault::Run)?;
        let failure = match saved {
            Committed::Saved(revision) => {
                drop(revision);
                None
            }
            Committed::Failed { failure, aborted } => Some((failure, aborted)),
        };
        let (status, diagnostic) = active.runtime_memory.record(&mut active.run, failure, required);
        if let Some(observation) = &mut active.observation {
            observation.finish_memory_store(status, diagnostic);
        }
        let done = active
            .runtime_memory
            .terminal
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        Ok(Step {
            done: Some(done),
            ..Step::default()
        })
    }

    pub(super) fn defer_memory_commit(&mut self, step: &mut Step) -> Result<(), WireFault> {
        let Some(binding) = &self.memory_binding else {
            return Ok(());
        };
        let Some(outcome) = &step.done else { return Ok(()) };
        if matches!(
            outcome.reason,
            Reason::Aborted | Reason::HostFailure { .. } | Reason::HistoryLimit { .. }
        ) {
            return Ok(());
        }
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
        if active.run.usage_required || active.sealed {
            return Ok(());
        }
        let Some(revision) = active.runtime_memory.state.revision() else {
            return Ok(());
        };
        let storage = self.memory.as_ref().ok_or(WireFault::Run(Fault::InvalidMemory))?;
        let input = storage.read(|memory| {
            Ok(Box::new(super::agent::MemoryWrite {
                snapshot: super::agent::MemorySnapshot(memory.snapshot().into()),
                expected_revision: revision.as_ref().map(super::runtime_memory::Revision::value),
            }))
        })?;
        let id = active.run.next_id().map_err(WireFault::Run)?;
        active.runtime_memory.state.begin_commit(id).map_err(WireFault::Run)?;
        active.runtime_memory.terminal = step.done.take();
        step.effects.push(Effect::MemoryStore {
            id,
            request: Request::Commit {
                binding_id: binding.id.clone(),
                key: binding.key.clone(),
                input,
                timeout_ms: binding.timeout_ms,
            },
        });
        Ok(())
    }
}

enum Receipt {
    Loaded(Load),
    Saved(Save),
}

fn store_effect(id: EffectId, request: Request) -> Step {
    Step {
        effects: vec![Effect::MemoryStore { id, request }],
        ..Step::default()
    }
}
