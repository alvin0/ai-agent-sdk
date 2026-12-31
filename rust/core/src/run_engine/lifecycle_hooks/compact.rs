//! Resolve maintenance callbacks with the session's captured registrations.
use super::{
    Decision, Event,
    admission::Delivery,
    dispatch::{Registry, Reply, Wave},
};
use crate::run_engine::{AgentRun, Fault, Step};

pub(in crate::run_engine) enum Action {
    Stop(String),
    Block,
    Proceed(String),
}

impl Registry {
    pub(in crate::run_engine) fn compact_wave(&self, trigger: &str, completed: bool) -> Option<Wave> {
        let event = if completed {
            Event::PostCompact
        } else {
            Event::PreCompact
        };
        self.wave(event, Some(trigger))
    }

    pub(in crate::run_engine) fn settle_compact(&self, wave: Wave, reply: Reply) -> Result<(Action, Delivery), Fault> {
        let event = wave.event;
        let mut delivery = Delivery::default();
        let (mut result, _) = self.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let action = if let Some(message) = result.stop.take() {
            Action::Stop(message)
        } else if matches!(result.decision, Some((Decision::Block, _))) {
            Action::Block
        } else {
            result.instructions.retain(|text| !text.is_empty());
            Action::Proceed(result.instructions.join("\n"))
        };
        delivery.append(event, result);
        Ok((action, delivery))
    }
}

impl super::work::Run {
    pub(in crate::run_engine) fn identify_compaction(&self, input: &mut super::typed::HookInput) {
        input.run_id = Some(self.run_id.clone());
        input.conversation_id = Some(self.conversation_id.clone());
        if let Some(worker) = &self.worker {
            input.agent_id = Some(worker.agent_id.clone());
            input.agent_type = Some(worker.agent_type.clone());
        }
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn keep_compact_hooks(
        &mut self,
        mut delivery: Delivery,
        action: &Action,
    ) -> Result<(), Fault> {
        self.account_hooks(std::mem::take(&mut delivery.handled));
        let stop = match action {
            Action::Stop(message) => Some(message.clone()),
            _ => None,
        };
        let work = self.lifecycle.as_mut().ok_or(Fault::CompletionOrder)?;
        work.compact.push((delivery, stop));
        Ok(())
    }

    /// What the hooks of a compaction said. The message of the one that stops the run comes back.
    pub(in crate::run_engine) fn complete_compact_hooks(&mut self, step: &mut Step) -> Result<Option<String>, Fault> {
        let Some(run) = self.lifecycle.as_mut() else {
            return Ok(None);
        };
        for (delivery, stop) in std::mem::take(&mut run.compact) {
            self.accept_tool_hooks(step, delivery)?;
            if stop.is_some() {
                return Ok(stop);
            }
        }
        Ok(None)
    }
}
