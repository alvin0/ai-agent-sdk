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
    pub(in crate::run_engine::session::team_sessions) team_id: String,
    pub(super) sequence: u64,
}

impl TeamIdentity {
    pub(super) const fn new(seed: String, team_id: String) -> Self {
        Self {
            seed,
            team_id,
            sequence: 0,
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
        let Some(peer) = owner.hosted.lookup(name).and_then(|id| owner.hosted.get(id)) else {
            return Ok(None);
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
