use super::{AgentRun, Input, JsonSession, Stamp};
use crate::model::Message;
use crate::run_engine::{
    HistoryEvent, Step,
    history_log::WithQueue,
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
        let reserved = message
            .as_ref()
            .map(|message| {
                self.log.stage_one(HistoryEvent::User {
                    message: message.clone(),
                })
            })
            .transpose()?;
        run.team_memory.clone_from(&self.team_memory);
        let captured = self.project_memory(run, message.as_ref(), (run_id, stamp))?;
        if message.is_some() && captured {
            run.memory_operations.record(crate::run_engine::report::Status::Success);
        }
        run.history = std::mem::take(&mut self.history);
        let previous = run.history.len();
        if let Some(message) = message {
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
            self.history = std::mem::take(&mut run.history);
        }
        admission
    }

    pub fn inject(&mut self, input: &str) -> Result<u32, WireFault> {
        let Injection { input, id } = decode(input)?;
        self.inject_message(input.into_message(&id).map_err(WireFault::Run)?)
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
        let input = input.or_else(|| {
            self.history.iter().rev().find(|message| {
                message
                    .extra
                    .get("source")
                    .and_then(|source| source.get("kind"))
                    .and_then(serde_json::Value::as_str)
                    == Some("user")
            })
        });
        memory.write(|memory| {
            if policy.auto_capture_objective
                && let Some(input) = input
            {
                memory.capture_once(input, &stamp.at).map_err(WireFault::Run)?;
            }
            run.memory_prompt = memory
                .render_message(format!("{run_id}:memory"), policy.max_injected_chars)
                .map_err(WireFault::Run)?
                .map(Arc::new);
            Ok(policy.auto_capture_objective)
        })
    }
}
