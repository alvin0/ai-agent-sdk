//! Re-read callback availability on admission without restarting a session's lifecycle.
use super::{Fault, Hook, JsonSession, WireFault};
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
    pub(in crate::run_engine::session) fn typed(conversation_id: String) -> Self {
        Self {
            background: None,
            worker: None,
            conversation_id,
            instructions: None,
            overlay: false,
            once: false,
        }
    }
}

impl super::super::agent::Session {
    /// Pass completed background tasks to the next projection, including between turns.
    /// No task is implicitly awaited by the engine.
    pub fn submit_background(&mut self, answers: Vec<super::super::agent::HookReply>) {
        if answers.is_empty() {
            return;
        }
        let batch = super::super::agent::HookReply::background(answers);
        if let Some(active) = &mut self.state.active {
            active.run.hold_background(batch);
        } else if let Some(host) = &mut self.state.lifecycle {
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
