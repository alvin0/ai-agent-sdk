use super::{AgentRun, Input, JsonSession, Stamp};
use crate::model::Message;
use crate::run_engine::{
    Fault, HistoryEvent, ModelFailure, Reason, Step,
    history_log::WithQueue,
    message_id::message_id,
    report::Status,
    wire::{WireFault, decode},
};
use serde::Deserialize;
use std::sync::Arc;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Injection {
    input: Input,
    id: String,
}

impl JsonSession {
    pub(super) fn admit(
        &mut self,
        run: &mut AgentRun,
        message: Option<Arc<Message>>,
        (run_id, stamp): (&str, &Stamp),
    ) -> Result<Step, WireFault> {
        let (reserved, refusal) = self.reserve_input(message.as_ref())?;
        run.team_memory.clone_from(&self.team_memory);
        let captured = match self.project_memory(run, message.as_ref(), (run_id, stamp)) {
            Err(WireFault::Run(Fault::HostFailure)) if self.config.caller_memory.is_some() => {
                run.history = std::mem::take(&mut self.history);
                return Self::refuse_input(run, crate::run_engine::store_call::failure()?);
            }
            result => result?,
        };
        if message.is_some() && captured {
            run.tallies.memory.record(Status::Success);
        }
        run.history = std::mem::take(&mut self.history);
        if let Some(reason) = refusal {
            return Self::refuse_input(run, reason);
        }
        let previous = run.history.len();
        run.recent_tool_results = self.log.recent_tool_results();
        if let Some(message) = message {
            run.history_needs_pairing |= crate::run_engine::history_pairing::tool_source(&message);
            run.history.push(message);
        }
        run.context = self.context_catalog.open(&run.history).map(Box::new);
        let admission = run.start().map_err(WireFault::Run).and_then(|step| {
            if let Some(reserved) = reserved {
                self.log.commit(vec![reserved]).map_err(WireFault::Run)?;
            }
            Ok(step)
        });
        if admission.is_err() {
            run.history.truncate(previous);
            if self.log.caller.is_some() && matches!(admission, Err(WireFault::Run(Fault::HostFailure))) {
                return Self::refuse_input(run, crate::run_engine::store_call::failure()?);
            }
            self.history = std::mem::take(&mut run.history);
        }
        admission
    }

    fn refuse_input(run: &mut AgentRun, reason: Reason) -> Result<Step, WireFault> {
        run.opened.skills = Some(Status::Success);
        let mut step = Step::default();
        run.finish(&mut step, reason);
        if let Some(work) = &mut run.lifecycle {
            work.leave_unstarted();
        }
        run.publish_with_notices(step).map_err(WireFault::Run)
    }

    fn reserve_input(
        &self,
        message: Option<&Arc<Message>>,
    ) -> Result<(Option<crate::run_engine::history_log::Pending>, Option<Reason>), WireFault> {
        let reserved = message
            .map(|message| {
                self.log.stage_one(HistoryEvent::User {
                    message: message.clone(),
                })
            })
            .transpose();
        let (reserved, refusal) = match reserved {
            Err(WireFault::Run(fault)) if fault.is_history_limit() => (
                None,
                Some(Reason::HistoryLimit {
                    message: fault.to_string(),
                }),
            ),
            Err(WireFault::Run(Fault::InvalidHistoryContent { message })) => (
                None,
                Some(Reason::Error {
                    failure: ModelFailure::refused_input(message),
                }),
            ),
            reserved => (reserved?, None),
        };
        Ok((reserved, refusal))
    }

    pub fn inject(&mut self, input: &str) -> Result<u32, WireFault> {
        let Injection { input, id } = decode(input)?;
        self.inject_message(input.into_message(&id, self.log.next_entry()).map_err(WireFault::Run)?)
    }

    pub(super) fn inject_message(&mut self, message: impl Into<Arc<Message>>) -> Result<u32, WireFault> {
        let message = message.into();
        if self.compaction.is_some() {
            return Err(WireFault::Run(crate::run_engine::Fault::AlreadyStarted));
        }
        if let Some(active) = &mut self.active {
            let changes_objective = crate::run_engine::deep::changes_objective(&message);
            let count = if active.run.input_is_parked() || active.run.injected.count() > 0 {
                self.log.queue(&mut active.run.injected, message)?
            } else {
                let count = self.log.append(vec![HistoryEvent::User {
                    message: message.clone(),
                }])?;
                active.run.history.push(message);
                active.committed_messages = active.run.history.len();
                count
            };
            if changes_objective {
                active.run.note_pending_objective().map_err(WireFault::Run)?;
            }
            return Ok(count);
        }
        self.commit_waiting()?;
        let count = self.log.append(vec![HistoryEvent::User {
            message: message.clone(),
        }])?;
        self.history.push(message);
        Ok(count)
    }

    /// What the session has said and heard until now, for a worker that starts from it.
    pub(super) fn lend_history(
        &self,
        worker: &mut crate::run_engine::history_log::HistoryLog,
    ) -> Result<(), WireFault> {
        let waiting = self
            .active
            .as_ref()
            .map_or(&self.waiting, |active| &active.run.injected);
        worker.inherit(&self.log, waiting)
    }

    pub(super) fn hold_input(
        &self,
        reserved: (usize, u64),
        message: impl Into<Arc<Message>>,
    ) -> Result<crate::run_engine::history_log::HeldInput, WireFault> {
        if self.compaction.is_some() {
            return Err(WireFault::Run(crate::run_engine::Fault::AlreadyStarted));
        }
        let queue = self
            .active
            .as_ref()
            .map_or(&self.waiting, |active| &active.run.injected);
        self.log.hold_input(queue, reserved, message.into())
    }

    pub(super) fn accept_held_input(
        &mut self,
        input: crate::run_engine::history_log::HeldInput,
    ) -> Result<u32, WireFault> {
        if self.active.is_some() || self.compaction.is_some() {
            return Err(WireFault::Run(crate::run_engine::Fault::AlreadyStarted));
        }
        self.commit_waiting()?;
        let (count, message) = self.log.commit_held(input)?;
        self.history.push(message);
        Ok(count)
    }

    pub(super) fn commit_waiting(&mut self) -> Result<(), WireFault> {
        if self.waiting.count() > 0 {
            let messages = self.waiting.entries().to_vec();
            self.log.append_queued(&mut self.waiting)?;
            self.history.extend(messages);
        }
        Ok(())
    }

    pub(super) fn checkpoint_history(&self) -> WithQueue<'_> {
        let queue = self
            .active
            .as_ref()
            .map_or(&self.waiting, |active| &active.run.injected);
        self.log.checkpoint(queue)
    }

    pub(super) fn project_memory(
        &mut self,
        run: &mut AgentRun,
        input: Option<&Arc<Message>>,
        (run_id, stamp): (&str, &Stamp),
    ) -> Result<bool, WireFault> {
        let Some((memory, policy)) = self.memory.as_mut().zip(self.memory_policy) else {
            return Ok(false);
        };
        // The inspection of stored prompts takes the objective from the history, before the input of this run.
        let host = self.lifecycle.as_ref().filter(|host| host.stored_input);
        let stored = host.and_then(|_| self.log.first_request());
        let input = stored.or(input.map(Arc::as_ref));
        if let Some(owner) = self.config.caller_memory {
            if let Some(input) = input.filter(|_| policy.auto_capture_objective) {
                super::caller_memory::capture(owner, input)?;
            }
            return Ok(policy.auto_capture_objective);
        }
        memory.write(|memory| {
            if policy.auto_capture_objective
                && let Some(input) = input
            {
                memory.capture_once(input, &stamp.at).map_err(WireFault::Run)?;
            }
            run.memory_prompt = memory
                .render_message(message_id(run_id, "memory"), policy.max_injected_chars)
                .map_err(WireFault::Run)?
                .map(Arc::new);
            Ok(policy.auto_capture_objective)
        })
    }
}
