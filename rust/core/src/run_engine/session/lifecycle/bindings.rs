//! Re-read callback availability on admission without restarting a session's lifecycle.
use super::{Fault, Hook, JsonSession, WireFault};
use crate::run_engine::lifecycle_hooks::skills::{Action, Input};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::run_engine::session) struct Bindings {
    #[serde(default)]
    journal: bool,
    #[serde(default)]
    records: bool,
    hooks: super::super::HookConfig,
    #[serde(default)]
    tool_policy: Vec<crate::run_engine::tool_policy::Callback>,
    lifecycle: Option<Vec<Hook>>,
}

impl super::Identity {
    pub(in crate::run_engine::session) fn typed(conversation_id: String, instructions: Option<String>) -> Self {
        Self {
            background: None,
            worker: None,
            conversation_id,
            instructions,
            overlay: false,
            once: false,
        }
    }
}

impl super::super::agent::Session {
    /// Pass completed background tasks to the next projection, including between turns.
    /// No task is implicitly awaited by the engine.
    pub fn submit_background(&mut self, answers: Vec<super::super::agent::HookReply>) {
        self.state.submit_background(answers);
    }
}

impl JsonSession {
    pub(in crate::run_engine::session) fn submit_background(&mut self, answers: Vec<super::super::agent::HookReply>) {
        if answers.is_empty() {
            return;
        }
        let batch = super::super::agent::HookReply::background(answers);
        if let Some(active) = &mut self.active {
            active.run.hold_background(batch);
        } else if let Some(host) = &mut self.lifecycle {
            host.inbox.hold(batch, (None, None));
        }
    }
}

impl Bindings {
    pub(in crate::run_engine::session) fn apply(self, session: &mut JsonSession) -> Result<(), WireFault> {
        if let Some((host, entries)) = session.lifecycle.as_mut().zip(self.lifecycle) {
            let current = host
                .registry
                .refresh(entries)
                .map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
            host.registry = std::sync::Arc::new(current);
        }
        if self.journal {
            session.log.caller = Some(0);
        }
        if self.records {
            session.config.caller_memory = Some(1);
        }
        session.config.hooks = self.hooks;
        session.config.tool_policy = self.tool_policy;
        Ok(())
    }
}

pub(in crate::run_engine::session) fn instruction_id(agent: &str, units: usize) -> Option<&str> {
    (units > 0).then_some(agent)
}

impl JsonSession {
    /// Advance the activation hooks for this session generation, initially empty.
    pub fn skill_lifecycle(&mut self, input: &str) -> Result<String, WireFault> {
        if self.lifecycle.is_none() {
            return Ok("null".into());
        }
        self.activation_action(crate::run_engine::wire::decode(input)?)?
            .packet()
    }

    pub(in crate::run_engine::session) fn ready_for_skills(&self) -> bool {
        self.active.is_some()
            || self
                .lifecycle_pending
                .as_ref()
                .is_some_and(|pending| !pending.machine.preparing())
    }

    pub(in crate::run_engine::session) fn activation_action(&mut self, input: Input) -> Result<Action, WireFault> {
        let Some(host) = &mut self.lifecycle else {
            return Ok(Action::Done);
        };
        let delivery = if let Some(pending) = &mut self.lifecycle_pending {
            &mut pending.machine.delivery
        } else {
            let run = self
                .active
                .as_mut()
                .and_then(|a| a.run.lifecycle.as_mut())
                .ok_or(WireFault::Run(Fault::CompletionOrder))?;
            run.activations.get_or_insert_default()
        };
        host.activations.advance(&host.registry, input, delivery)
    }
}
