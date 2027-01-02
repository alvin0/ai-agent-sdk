//! Re-read callback availability on admission without restarting a session's lifecycle.
use super::{Fault, Hook, JsonSession, WireFault};
use crate::run_engine::lifecycle_hooks::skills::{Action, Input};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session) struct Identity {
    #[serde(skip_serializing)]
    pub(super) background: Option<crate::run_engine::lifecycle_hooks::dispatch::Background>,
    #[serde(default, skip_serializing)]
    pub(super) transferred: Option<Vec<Transfer>>,
    #[serde(skip_serializing)]
    pub(super) worker: Option<crate::run_engine::lifecycle_hooks::session::Worker>,
    pub(super) conversation_id: String,
    pub(super) instructions: Option<String>,
    #[serde(default)]
    pub(super) overlay: bool,
    /// The session closes behind this run.
    #[serde(default, skip_serializing)]
    pub(super) once: bool,
}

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

impl Identity {
    pub(in crate::run_engine::session) fn typed(conversation_id: String, instructions: Option<String>) -> Self {
        Self {
            background: None,
            transferred: None,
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

/// A completed wave keeps its original event list. The receiving scope may expose a different subset of hooks.
#[derive(Deserialize)]
pub(super) struct Transfer {
    entries: Vec<Hook>,
    answers: crate::run_engine::lifecycle_hooks::dispatch::Background,
}

impl super::Host {
    pub(super) fn accept_transferred(&mut self, groups: Option<Vec<Transfer>>) -> Result<(), WireFault> {
        use crate::run_engine::lifecycle_hooks::{admission::Delivery, dispatch::Registry};
        let mut delivery = Delivery::default();
        let Some(groups) = groups else { return Ok(()) };
        for group in groups {
            let registry = Registry::capture(group.entries).map_err(|_| WireFault::Run(Fault::InvalidConfig))?;
            registry
                .import(group.answers, &mut delivery)
                .map_err(|_| WireFault::Run(Fault::CompletionOrder))?;
        }
        self.inbox.borrow(delivery);
        Ok(())
    }

    fn accept_local(
        &mut self,
        answers: Option<crate::run_engine::lifecycle_hooks::dispatch::Background>,
    ) -> Result<(), WireFault> {
        let Some(batch) = answers else { return Ok(()) };
        self.registry
            .transfer(&batch)
            .map_err(|_| WireFault::Run(Fault::CompletionOrder))?;
        self.inbox.hold(batch, (None, None));
        Ok(())
    }
}

impl super::super::agent::Session {
    /// Deliver completed work from a different scope in this session. No new handler is invoked.
    /// Supply the original hook order. Invalid slots and foreground receipts are rejected.
    pub fn import_background(
        &mut self,
        hooks: &[super::super::agent::Hook],
        replies: Vec<super::super::agent::HookReply>,
    ) -> Result<(), super::super::agent::Error> {
        use super::super::agent::{Error, HookReply};
        if replies.is_empty() {
            return Ok(());
        }
        let host = self
            .state
            .lifecycle
            .as_mut()
            .ok_or_else(|| Error::config("missing lifecycle"))?;
        let entries = super::super::agent::Hook::registry(hooks)?;
        let answers = HookReply::background(replies);
        host.accept_transferred(Some(vec![Transfer { entries, answers }]))
            .map_err(|_| Error::config("invalid lifecycle scope reply"))
    }

    /// Transfer finished handlers from a previous invocation of this same direct scope.
    /// A reply for an unknown or foreground registration is rejected before projection.
    pub fn transfer_background(
        &mut self,
        answers: Vec<super::super::agent::HookReply>,
    ) -> Result<(), super::super::agent::Error> {
        use super::super::agent::{Error, HookReply};
        if answers.is_empty() {
            return Ok(());
        }
        let Some(host) = self.state.lifecycle.as_mut() else {
            return Err(Error::config("missing lifecycle"));
        };
        host.accept_local(Some(HookReply::background(answers)))
            .map_err(|_| Error::config("invalid lifecycle scope reply"))
    }
}
