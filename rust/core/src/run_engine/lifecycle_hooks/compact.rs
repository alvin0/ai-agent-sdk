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

    pub(in crate::run_engine) fn settle_compact(
        &self,
        wave: Wave,
        reply: Reply,
        run: Option<&mut AgentRun>,
    ) -> Result<Action, Fault> {
        let event = wave.event;
        let mut delivery = Delivery::default();
        delivery.copy_failed = reply.copy_failed;
        let (mut result, _) = self.settle(wave, reply).map_err(|_| Fault::CompletionKind)?;
        let action = if let Some(message) = result.stop.take() {
            Action::Stop(message)
        } else if matches!(result.decision, Some((Decision::Block, _))) {
            Action::Block
        } else {
            Action::Proceed(result.instructions.join("\n\n"))
        };
        delivery.append(event, result);
        if let Some(run) = run {
            let stop = match &action {
                Action::Stop(message) => Some(message.clone()),
                _ => None,
            };
            run.lifecycle
                .as_mut()
                .ok_or(Fault::CompletionOrder)?
                .compact
                .push((delivery, stop));
        }
        Ok(action)
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn complete_compact_hooks(&mut self, step: &mut Step) -> Result<bool, Fault> {
        let Some(run) = self.lifecycle.as_mut() else {
            return Ok(false);
        };
        for (delivery, stop) in std::mem::take(&mut run.compact) {
            self.accept_tool_hooks(step, delivery)?;
            if let Some(message) = stop {
                self.stop_from_hook(step, message);
                return Ok(true);
            }
        }
        Ok(false)
    }
}
