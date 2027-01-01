//! Compose an ordered set of persistent sessions. An explicit lead can appear anywhere in the list.
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

/// One composition prepared before the team or any of its sessions is created.
#[derive(Clone, Copy)]
pub struct Composition {
    explicit_lead: bool,
}

/// Synchronous session attachment. Agent execution starts only after all bindings are live.
pub trait Attachment<T> {
    /// A team address that can be removed if a later attachment fails.
    type Address;
    /// Original setup or teardown error.
    type Error;

    /// Create and bind one session. No session may be retained on failure.
    fn attach(&mut self, member: T, plan: Composition) -> Result<Self::Address, Self::Error>;
    /// Undo an earlier attachment, in reverse order.
    fn detach(&mut self, name: Self::Address) -> Result<(), Self::Error>;
}

impl Composition {
    /// Check every declared role before allowing the first attachment.
    /// An empty list and a second explicit lead are errors.
    pub fn inspect<E>(
        leads: impl IntoIterator<Item = Result<bool, E>>,
        invalid: impl FnOnce(&'static str) -> E,
    ) -> Result<Self, E> {
        let mut seen = false;
        let mut explicit_lead = false;
        let mut multiple = false;
        for lead in leads {
            seen = true;
            let lead = lead?;
            multiple |= explicit_lead && lead;
            explicit_lead |= lead;
        }
        if !seen {
            return Err(invalid("defined agent team requires at least one member"));
        }
        if multiple {
            return Err(invalid("defined agent team can have only one lead"));
        }
        Ok(Self { explicit_lead })
    }

    /// A missing role becomes a peer if there is an explicit lead. Otherwise the live roster chooses.
    pub fn role<T>(self, role: Option<T>, peer: impl FnOnce() -> T) -> Option<T> {
        role.or_else(|| self.explicit_lead.then(peer))
    }

    /// Attach in declaration order. On failure remove only the members of this composition.
    pub fn connect<T, H: Attachment<T> + ?Sized>(
        self,
        host: &mut H,
        members: impl IntoIterator<Item = T>,
    ) -> Result<(), H::Error> {
        let mut attached = Vec::new();
        for member in members {
            match host.attach(member, self) {
                Ok(name) => attached.push(name),
                Err(error) => {
                    attached.into_iter().rev().try_for_each(|name| host.detach(name))?;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    /// Error text for an exact lookup. A member's agent id is never an alias for its chosen address.
    pub fn missing(name: &str) -> String {
        format!("unknown defined team member '{name}'")
    }
}

pub(super) fn connect(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = host("members", Value::Null)?.as_u64().unwrap_or_default();
    let leads = (0..count).map(|index| host("lead", json!(index)).map(|v| v == true));
    let plan = Composition::inspect(leads, |reason| Fault::new("TypeError", reason))?;
    host("team", Value::Null)?;
    plan.connect(host, 0..count)?;
    Ok(Value::Null)
}

impl Attachment<u64> for Effect<'_> {
    type Address = Value;
    type Error = Fault;

    fn attach(&mut self, index: u64, plan: Composition) -> Result<Value, Fault> {
        let identity = self("identity", json!(index))?;
        let name = super::board::field(&identity, "name");
        let role = identity.get("role").filter(|value| !value.is_null()).cloned();
        let role = plan.role(role, || json!("peer"));
        self("attach", json!({ "index": index, "name": name, "role": role }))?;
        Ok(name.clone())
    }

    fn detach(&mut self, name: Value) -> Result<(), Fault> {
        self("detach", name)?;
        Ok(())
    }
}

pub(super) fn unknown_member(name: &Value) -> Fault {
    Fault::new("Error", Composition::missing(name.as_str().unwrap_or_default()))
}

use super::Roster;
use crate::run_engine::resident::TeamRole;

/// A local session supplied by the application. No worker is implicitly created.
pub struct DefinedMember<T> {
    /// Optional address. The agent id is used when absent.
    pub name: Option<String>,
    /// Stable identity of the definition.
    pub agent_id: String,
    /// By default the first address leads unless an explicit lead is provided.
    pub role: Option<TeamRole>,
    /// Host resources for this session, including its registry and model.
    pub session: T,
}

/// A session admitted to one local address. Its slot survives multiple runs.
pub struct JoinedMember<T> {
    /// Exact address for sending work or looking up the session.
    pub name: String,
    /// Role after applying defaults against the live team.
    pub role: TeamRole,
    /// Unique key for this attachment, never reused after detaching.
    pub slot: u32,
    /// Host session resources provided at admission.
    pub session: T,
}

struct Staged<'a, T> {
    roster: &'a mut Roster,
    sessions: Vec<JoinedMember<T>>,
}

impl<T> DefinedMember<T> {
    /// Resolve the requested address before asking for tools. Defaults to the agent id.
    pub fn address(&self) -> &str {
        {
            let Ok(name) = Roster::member_name(self.name.as_deref(), || {
                Ok::<_, std::convert::Infallible>(self.agent_id.as_str())
            });
            name
        }
    }
}

impl<T> Attachment<DefinedMember<T>> for Staged<'_, T> {
    type Address = (String, u32);
    type Error = String;

    fn attach(&mut self, member: DefinedMember<T>, plan: Composition) -> Result<Self::Address, String> {
        let name = Roster::member_name(member.name, || Ok::<_, String>(member.agent_id))?;
        let label = "A2A member name";
        super::validation::required_text(Some(&name), label)
            .and_then(|text| super::validate_member_name(text, label))
            .map_err(|error| error.message)?;
        self.roster.admit(&name)?;
        let request = plan.role(member.role, || TeamRole::Peer);
        let lead = self.roster.local_role(request.map(|role| role == TeamRole::Lead))?;
        let role = if lead { TeamRole::Lead } else { TeamRole::Peer };
        let slot = self.roster.next_slot()?;
        self.roster.insert(name.clone(), (true, lead), slot);
        self.sessions.push(JoinedMember {
            name: name.clone(),
            role,
            slot,
            session: member.session,
        });
        Ok((name, slot))
    }

    fn detach(&mut self, (name, slot): Self::Address) -> Result<(), String> {
        self.roster.remove(&name, true, Some(slot));
        self.sessions.pop();
        Ok(())
    }
}

impl Roster {
    /// Install a complete graph in declaration order. Roll back only this graph if an attachment fails.
    /// Existing members remain connected, even if a later definition requests one of their addresses.
    pub fn define<T>(&mut self, entries: Vec<DefinedMember<T>>) -> Result<Vec<JoinedMember<T>>, String> {
        let leads = entries.iter().map(|entry| Ok(entry.role == Some(TeamRole::Lead)));
        let plan = Composition::inspect(leads, String::from)?;
        let mut staged = Staged {
            roster: self,
            sessions: Vec::with_capacity(entries.len()),
        };
        plan.connect(&mut staged, entries)?;
        Ok(staged.sessions)
    }
}

#[cfg(test)]
mod tests {
    use super::{DefinedMember, Roster, TeamRole};

    fn member(name: &str, role: Option<TeamRole>) -> DefinedMember<()> {
        DefinedMember {
            name: None,
            agent_id: name.to_owned(),
            role,
            session: (),
        }
    }

    #[test]
    fn failure_rolls_back_only_the_current_graph() -> Result<(), String> {
        let mut roster = Roster::new("desk".to_owned(), 4.0);
        let first = roster.define(vec![member("old", Some(TeamRole::Peer))])?;
        let failed = roster.define(vec![member("writer", None), member("old", None)]);
        assert!(failed.is_err());
        assert_eq!(roster.require("old", true).ok(), first.first().map(|entry| entry.slot));
        assert!(roster.require("writer", true).is_err());
        let group = roster.define(vec![member("writer", None), member("editor", Some(TeamRole::Lead))])?;
        let roles = group.iter().map(|member| member.role).collect::<Vec<_>>();
        assert_eq!(roles, vec![TeamRole::Peer, TeamRole::Lead]);
        Ok(())
    }
}
