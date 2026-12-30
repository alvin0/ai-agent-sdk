//! Keep external member metadata in Rust and use opaque IDs for host capabilities.
use super::linked_delivery::SendId;
use crate::run_engine::session::host_member_outcome::{HostOutcome, Status};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    num::NonZeroU32,
};
const MAX_ARCHIVED_PEERS: usize = 256;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct PeerId(NonZeroU32);

impl PeerId {
    pub(super) fn number(self) -> u32 {
        self.0.get()
    }

    pub(super) fn from_wire(value: u32) -> Option<Self> {
        NonZeroU32::new(value).map(Self)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Rejection {
    Duplicate,
    Name,
    Description,
    Instructions,
    Lead,
    Capacity,
    Identity,
    Running,
    Unknown,
    Exhausted,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Metadata {
    pub(super) name: String,
    pub(super) agent_id: Option<String>,
    pub(super) attached_at: Option<String>,
    #[serde(default)]
    pub(super) previous: bool,
    pub(super) description: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Local {
    conversation_id: String,
    instructions: Option<String>,
    #[serde(default)]
    lead: bool,
    #[serde(default)]
    running: bool,
    #[serde(default)]
    tools: ToolAccess,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ToolAccess {
    #[default]
    Full,
    Reporting,
    Disabled,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Remote {
    pub(super) protocol: Option<String>,
}

pub(super) enum Kind {
    Local(Local),
    Remote(Remote),
}

pub(super) struct Peer {
    pub(super) metadata: Metadata,
    kind: Kind,
    pub(super) outcome: Option<HostOutcome>,
    pub(super) transport_error: Option<String>,
    active_wake: Option<SendId>,
    waiting_wake: Option<SendId>,
}

const LOCAL_DELIVERIES: &[&str] = &["quiet", "wakeup"];
const REMOTE_DELIVERIES: &[&str] = &["wakeup"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct View<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<&'a str>,
    kind: &'static str,
    role: &'static str,
    pub(super) status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) conversation_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) protocol: Option<&'a str>,
    deliveries: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) outcome: Option<&'a HostOutcome>,
}

impl Peer {
    pub(super) fn view(&self, supplied_running: Option<bool>) -> View<'_> {
        let (kind, conversation_id, protocol, deliveries, running) = match &self.kind {
            Kind::Local(meta) => (
                "local",
                Some(meta.conversation_id.as_str()),
                Some("in-process"),
                LOCAL_DELIVERIES,
                supplied_running.unwrap_or(meta.running),
            ),
            Kind::Remote(meta) => (
                "remote",
                None,
                meta.protocol.as_deref(),
                REMOTE_DELIVERIES,
                supplied_running.unwrap_or_default(),
            ),
        };
        let error = match self.kind {
            Kind::Local(_) => self.outcome.as_ref().and_then(HostOutcome::error),
            Kind::Remote(_) => self.transport_error.as_deref(),
        };
        View {
            name: &self.metadata.name,
            agent_id: self.metadata.agent_id.as_deref(),
            kind,
            role: "peer",
            status: crate::team::member_support::member_status(error.is_some(), false, running),
            conversation_id,
            protocol,
            description: self.metadata.description.as_deref(),
            error,
            outcome: self.outcome.as_ref(),
            deliveries,
        }
    }

    pub(super) fn wake_active(&self) -> bool {
        self.active_wake.is_some()
    }

    pub(super) fn request_wake(&mut self, id: SendId) -> Option<SendId> {
        if self.active_wake.is_some() {
            self.waiting_wake = Some(id);
            None
        } else {
            self.active_wake = Some(id);
            Some(id)
        }
    }

    /// End a wake and give the one that waits. With `absorb` the wake goes on and answers that one too.
    pub(super) fn finish_wake(&mut self, id: SendId, absorb: bool) -> Option<SendId> {
        if self.active_wake != Some(id) {
            return None;
        }
        let waiting = self.waiting_wake.take();
        if absorb {
            return None;
        }
        self.active_wake = waiting;
        self.active_wake
    }

    pub(super) fn remote(&self) -> bool {
        matches!(self.kind, Kind::Remote(_))
    }

    pub(super) fn tool_access(&self) -> ToolAccess {
        match &self.kind {
            Kind::Local(local) => local.tools,
            Kind::Remote(_) => ToolAccess::Full,
        }
    }

    pub(super) fn instructions(&self) -> Option<&str> {
        match &self.kind {
            Kind::Local(local) => local.instructions.as_deref(),
            Kind::Remote(_) => None,
        }
    }
}

pub(super) struct TimelinePeer<'a> {
    pub(super) id: PeerId,
    pub(super) metadata: &'a Metadata,
    pub(super) attached: bool,
    pub(super) status: Option<Status>,
    pub(super) conversation: Option<&'a str>,
}

#[derive(Default)]
pub(super) struct HostedPeers {
    detached: BTreeMap<PeerId, (Metadata, Option<Status>)>,
    by_name: BTreeMap<String, PeerId>,
    peers: BTreeMap<PeerId, Peer>,
    last: u32,
    archived: BTreeMap<String, Peer>,
    archive_order: VecDeque<String>,
}

impl HostedPeers {
    pub(super) fn empty(&self) -> bool {
        self.peers.is_empty() && self.detached.is_empty()
    }

    pub(super) fn lookup(&self, name: &str) -> Option<PeerId> {
        self.by_name.get(name).copied()
    }

    pub(super) fn members(&self) -> impl Iterator<Item = (PeerId, &Peer)> {
        self.peers.iter().map(|(id, member)| (*id, member))
    }

    pub(super) fn timeline(&self) -> Vec<TimelinePeer<'_>> {
        let active = self.members().map(|(id, peer)| TimelinePeer {
            id,
            metadata: &peer.metadata,
            attached: true,
            status: peer.outcome.as_ref().map(HostOutcome::status),
            conversation: peer.view(None).conversation_id,
        });
        let past = self.detached.iter().map(|(&id, (metadata, status))| TimelinePeer {
            id,
            metadata,
            attached: false,
            status: *status,
            conversation: None,
        });
        let mut peers: Vec<_> = active.chain(past).collect();
        peers.sort_unstable_by_key(|peer| peer.id);
        peers
    }

    pub(super) fn get(&self, id: PeerId) -> Option<&Peer> {
        self.peers.get(&id)
    }

    pub(super) fn get_mut(&mut self, id: PeerId) -> Option<&mut Peer> {
        self.peers.get_mut(&id)
    }

    pub(super) fn admit(
        &mut self,
        (metadata, kind): (Metadata, Kind),
        (managed_name_taken, reserved, limit, metadata_limit): (bool, usize, usize, usize),
    ) -> Result<PeerId, Rejection> {
        crate::team::validate_member_name(&metadata.name, "A2A member name").map_err(|_| Rejection::Name)?;
        if managed_name_taken || self.by_name.contains_key(&metadata.name) {
            return Err(Rejection::Duplicate);
        }
        if reserved.saturating_add(self.peers.len()) >= limit {
            return Err(Rejection::Capacity);
        }
        validate_metadata(metadata.description.as_deref(), metadata_limit, Rejection::Description)?;
        match &kind {
            Kind::Local(local) => {
                if metadata.agent_id.as_deref().is_none_or(str::is_empty) {
                    return Err(Rejection::Identity);
                }
                if local.lead {
                    return Err(Rejection::Lead);
                }
                validate_metadata(local.instructions.as_deref(), metadata_limit, Rejection::Instructions)?;
            }
            Kind::Remote(_) => {}
        }
        let id = self
            .last
            .checked_add(1)
            .and_then(NonZeroU32::new)
            .ok_or(Rejection::Exhausted)?;
        self.last = id.get();
        let id = PeerId(id);
        if self.archived.remove(&metadata.name).is_some() {
            self.archive_order.retain(|name| name != &metadata.name);
        }
        self.detached.retain(|_, (previous, _)| previous.name != metadata.name);
        self.by_name.insert(metadata.name.clone(), id);
        self.peers.insert(
            id,
            Peer {
                metadata,
                kind,
                outcome: None,
                transport_error: None,
                active_wake: None,
                waiting_wake: None,
            },
        );
        Ok(id)
    }

    pub(super) fn result_at(&self, name: &str) -> Option<&Peer> {
        if let Some(id) = self.lookup(name) {
            return self.get(id);
        }
        self.archived.get(name)
    }

    pub(super) fn detach(&mut self, id: PeerId, running: bool) -> Result<(), Rejection> {
        if running || self.peers.get(&id).is_some_and(Peer::wake_active) {
            return Err(Rejection::Running);
        }
        let removed = self.peers.remove(&id).ok_or(Rejection::Unknown)?;
        let name = removed.metadata.name.clone();
        self.by_name.remove(&name);
        if removed.remote() {
            // The timeline keeps identity and status, never a transport or its result.
            let mut metadata = removed.metadata;
            metadata.description = None;
            self.detached
                .insert(id, (metadata, removed.outcome.as_ref().map(HostOutcome::status)));
            if self.detached.len() > MAX_ARCHIVED_PEERS {
                self.detached.pop_first();
            }
        } else {
            self.archive_order.retain(|candidate| candidate != &name);
            self.archive_order.push_back(name.clone());
            self.archived.insert(name, removed);
            if self.archive_order.len() > MAX_ARCHIVED_PEERS
                && let Some(retired) = self.archive_order.pop_front()
            {
                self.archived.remove(&retired);
            }
        }
        Ok(())
    }
}

fn validate_metadata(value: Option<&str>, limit: usize, reason: Rejection) -> Result<(), Rejection> {
    if let Some(value) = value
        && (crate::provider_http::policy::js_trim(value).is_empty() || crate::js_json_utf16::text_size(value).1 > limit)
    {
        return Err(reason);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{HostedPeers, Kind, Local, Metadata, Rejection, ToolAccess};

    #[test]
    fn an_old_capability_cannot_detach_a_replacement_with_the_same_name() -> Result<(), Rejection> {
        let mut roster = HostedPeers::default();
        let local = || {
            (
                Metadata {
                    name: "worker".into(),
                    agent_id: Some("shared".into()),
                    attached_at: None,
                    previous: false,
                    description: None,
                },
                Kind::Local(Local {
                    conversation_id: "session".into(),
                    instructions: None,
                    lead: false,
                    running: false,
                    tools: ToolAccess::Full,
                }),
            )
        };
        let old = roster.admit(local(), (false, 1, 2, 1024))?;
        assert!(matches!(
            roster.admit(local(), (false, 1, 2, 1024)),
            Err(Rejection::Duplicate)
        ));
        assert!(matches!(roster.detach(old, true), Err(Rejection::Running)));
        assert!(roster.get(old).is_some());
        roster.detach(old, false)?;
        let replacement = roster.admit(local(), (false, 1, 2, 1024))?;
        assert_ne!(old, replacement);
        assert!(matches!(roster.detach(old, false), Err(Rejection::Unknown)));
        assert_eq!(roster.lookup("worker"), Some(replacement));
        Ok(())
    }
}

#[cfg(test)]
mod retention;
