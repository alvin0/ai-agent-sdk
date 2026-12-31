//! Stable identities for owned team messages.
use super::super::JsonTeamSessions;
use super::{ManagedFault, hosted_peers::ToolAccess};
use crate::{
    model::{ContentBlock, ExtraFields, Message},
    run_engine::{Fault, wire::WireFault},
};
use serde_json::json;

pub(super) struct TeamIdentity {
    pub(super) seed: String,
    lead_guidance: String,
    pub(in crate::run_engine::session::team_sessions) team_id: String,
    pub(super) sequence: u64,
}

impl TeamIdentity {
    pub(super) const fn new(seed: String, team_id: String, lead_guidance: String) -> Self {
        Self {
            seed,
            team_id,
            sequence: 0,
            lead_guidance,
        }
    }

    pub(super) fn unframed_notice(&mut self, body: String) -> Result<Message, WireFault> {
        let message = self.allocate()?;
        Ok(Message {
            role: "user".into(),
            content: vec![content(body)],
            extra: ExtraFields::from_iter([
                (
                    "source".into(),
                    json!({ "kind": "app", "producer": "managed-team-settlement" }),
                ),
                ("id".into(), json!(message)),
            ]),
        })
    }

    pub(super) fn allocate(&mut self) -> Result<String, WireFault> {
        let counter = self.sequence;
        self.sequence = counter.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        Ok(crate::run_engine::trace::message_id(
            b"agent-sdk team message\0",
            self.seed.as_bytes(),
            counter,
        ))
    }
}

pub(super) fn content(text: String) -> ContentBlock {
    ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), json!(text))]),
    }
}

impl JsonTeamSessions {
    pub fn peer_instructions(&self, name: &str) -> Result<Option<String>, ManagedFault> {
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let Some(peer) = owner
            .peers
            .hosted
            .lookup(name)
            .and_then(|id| owner.peers.hosted.get(id))
        else {
            use crate::team::managed_catalog::Access;
            let access = owner.address(name).map(|member| owner.tool_access(member));
            let disabled = matches!(access, Some(Access::Disabled));
            let full = !disabled && !matches!(access, Some(Access::Reporting));
            let mut text = owner.identity.member_instructions(name, full, disabled);
            if name == owner.lead_name {
                text.push(' ');
                text.push_str(&owner.identity.lead_guidance);
            } else if let Some(member) = owner.address(name)
                && let Some(worker) = owner.members.worker(super::worker_id(member)?)
            {
                let role = owner.member_role(member);
                let guidance = super::managed_prompt::worker_guidance(
                    name,
                    worker.registration.writes(),
                    owner.member_tool_access(member),
                    (owner.model_tool_surface, role.as_ref().map(|r| r.instructions())),
                );
                text.push(' ');
                text.push_str(&guidance);
            }
            return Ok(Some(text));
        };
        let access = peer.tool_access();
        let coordinating = matches!(access, ToolAccess::Full);
        let disabled = matches!(access, ToolAccess::Disabled);
        let mut text = owner.identity.member_instructions(name, coordinating, disabled);
        if let Some(instructions) = peer.instructions() {
            text.push(' ');
            text.push_str(instructions);
        }
        Ok(Some(text))
    }
}

impl TeamIdentity {
    pub(super) fn member_instructions(&self, name: &str, coordinating: bool, disabled: bool) -> String {
        crate::team::member_support::instructions(&self.team_id, name, coordinating, disabled)
    }
}
/// The task of a worker is the objective that its memory keeps. A worker that continues
/// the conversation of the lead keeps the request that started it.
pub(super) fn capture_task(session: &mut super::JsonSession, task: &str) -> Result<(), WireFault> {
    let Some(memory) = &mut session.memory else {
        return Ok(());
    };
    let objective = session.log.first_request().cloned().unwrap_or_else(|| Message {
        role: "user".into(),
        content: vec![content(task.to_owned())],
        extra: ExtraFields::default(),
    });
    if let Some(owner) = session.config.caller_memory {
        if session
            .memory_policy
            .is_some_and(|policy| policy.auto_capture_objective)
        {
            super::super::super::caller_memory::capture(owner, &objective)?;
        }
        return Ok(());
    }
    let at = session
        .config
        .initialized_at
        .as_deref()
        .ok_or(WireFault::Run(Fault::InvalidMemory))?;
    memory.write(|memory| memory.capture_objective(&objective, at).map_err(WireFault::Run))
}

impl super::Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn team_id(&self) -> &str {
        &self.identity.team_id
    }

    pub(in crate::run_engine::session::team_sessions) fn timeline_events(
        &mut self,
    ) -> Vec<super::super::resident::AgentTeamEvent> {
        self.timeline.drain(&self.identity.team_id)
    }
}
