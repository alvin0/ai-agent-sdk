//! Reserve ready worker setup capabilities before handing work to the host.
pub(super) mod barriers;
pub(super) mod captures;
pub(super) mod continuations;

use super::{MemberId, coordinator::WorkerGuards};
use crate::run_engine::{Fault, session::SessionConfig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct SetupId(u32);

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Source {
    Template,
    Lead,
    Worker,
    Factory,
}

#[derive(Clone, Copy)]
struct Pending {
    source: Option<Source>,
    id: SetupId,
    expires_at: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    kind: ReceiptKind,
    config: Option<Box<SessionConfig>>,
    agent_id: Option<String>,
    conversation_id: Option<String>,
    message: Option<String>,
    inheritance: Option<WorkerGuards>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ReceiptKind {
    Configured,
    Template,
    Failed,
    Cancelled,
}

pub(super) enum SessionSource {
    Template,
    Supplied(Box<SessionConfig>),
}

/// Lead application tools and generated controls belong to different live catalogs.
#[derive(Serialize)]
pub(super) struct SkillSelection {
    lead: Vec<u32>,
    worker: Vec<u32>,
}

fn inherit_tools(template: &SessionConfig, config: &mut SessionConfig) -> Option<SkillSelection> {
    use crate::run_engine::protocol::ToolRegistration;
    if template.managed_skill_tools.is_empty() && config.managed_skill_tools.is_empty() {
        config.tools.clone_from(&template.tools);
        return None;
    }
    let mut lead = Vec::new();
    let mut worker = Vec::new();
    let mut tools = Vec::new();
    for (slot, tool) in (0u32..).zip(&template.tools) {
        if !matches!(tool, ToolRegistration::Managed(_)) && !tool.generated_skill(&template.managed_skill_tools) {
            lead.push(slot);
            tools.push(tool.clone());
        }
    }
    for (slot, tool) in (0u32..).zip(config.tools.drain(..)) {
        if tool.generated_skill(&config.managed_skill_tools) {
            worker.push(slot);
            tools.push(tool);
        }
    }
    config.tools = tools;
    Some(SkillSelection { lead, worker })
}

impl SessionSource {
    pub(super) fn resolve(
        self,
        template: &SessionConfig,
        initialized_at: String,
        inherit: bool,
    ) -> (SessionConfig, Option<SkillSelection>) {
        match self {
            Self::Template => (template.copy_for_worker(initialized_at), None),
            Self::Supplied(mut config) => {
                config.initialized_at = Some(initialized_at);
                let skills = if inherit {
                    inherit_tools(template, &mut config)
                } else {
                    None
                };
                (*config, skills)
            }
        }
    }
}

pub(super) struct Configured {
    pub(super) session: SessionSource,
    pub(super) agent_id: String,
    pub(super) conversation_id: Option<String>,
    pub(super) inheritance: Option<WorkerGuards>,
}

impl Receipt {
    fn checked(self) -> Result<Outcome<Configured>, Fault> {
        match (self.kind, self.config, self.agent_id, self.message, self.inheritance) {
            (ReceiptKind::Configured, Some(session), Some(agent_id), None, inheritance) => {
                Ok(Outcome::Ready(Configured {
                    session: SessionSource::Supplied(session),
                    conversation_id: self.conversation_id,
                    agent_id,
                    inheritance,
                }))
            }
            (ReceiptKind::Template, None, Some(agent_id), None, Some(guards)) => Ok(Outcome::Ready(Configured {
                session: SessionSource::Template,
                conversation_id: None,
                agent_id,
                inheritance: Some(guards),
            })),
            (ReceiptKind::Failed, None, None, Some(message), None) => Ok(Outcome::Failed(message)),
            (ReceiptKind::Cancelled, None, None, None, None) => Ok(Outcome::Cancelled),
            _ => Err(Fault::CompletionKind),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Outcome<C> {
    Ready(C),
    Failed(String),
    Cancelled,
    Expired,
    Stale,
}

#[derive(Default)]
pub(super) struct Setups {
    next: u32,
    pending: BTreeMap<MemberId, Pending>,
}

impl Setups {
    pub(super) fn source(&self, member: MemberId, id: SetupId) -> Option<Source> {
        self.pending.get(&member).filter(|p| p.id == id)?.source
    }
    pub(super) fn reserve(
        &mut self,
        member: MemberId,
        (now, timeout_ms): (f64, Option<u32>),
        source: Option<Source>,
    ) -> Result<SetupId, Fault> {
        if self.pending.contains_key(&member) {
            return Err(Fault::AlreadyStarted);
        }
        let id = SetupId(self.next);
        self.next = self.next.checked_add(1).ok_or(Fault::IdExhausted)?;
        let expires_at = timeout_ms.map(|timeout| now + f64::from(timeout));
        self.pending.insert(member, Pending { id, expires_at, source });
        Ok(id)
    }

    pub(super) fn accept(
        &mut self,
        (member, id): (MemberId, SetupId),
        now: f64,
        receipt: Receipt,
    ) -> Result<Outcome<Configured>, Fault> {
        self.settle((member, id), now, receipt.checked()?)
    }

    pub(super) fn settle<C>(
        &mut self,
        (member, id): (MemberId, SetupId),
        now: f64,
        outcome: Outcome<C>,
    ) -> Result<Outcome<C>, Fault> {
        if id.0 >= self.next {
            return Err(Fault::CompletionOrder);
        }
        let Some(pending) = self.pending.get(&member).filter(|pending| pending.id == id) else {
            return Ok(Outcome::Stale);
        };
        let expired = pending.expires_at.is_some_and(|deadline| now >= deadline);
        self.pending.remove(&member);
        if expired && !matches!(outcome, Outcome::Cancelled) {
            return Ok(Outcome::Expired);
        }
        Ok(outcome)
    }

    pub(super) fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn cancel(&mut self, member: MemberId) -> Option<SetupId> {
        self.pending.remove(&member).map(|pending| pending.id)
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, MemberId, Outcome, Receipt, Setups};

    #[test]
    fn admits_fractional_tool_deadlines_in_a_setup_receipt() -> Result<(), Box<dyn std::error::Error>> {
        let receipt: Receipt = crate::run_engine::wire::decode(concat!(
            r#"{"kind":"configured","agentId":"proof","config":{"provider":"offline","model":"gpt-6-luna","#,
            r#""maxParallel":1,"tools":[],"maxToolDuration":12.5}}"#,
        ))?;
        let Outcome::Ready(configured) = receipt.checked()? else {
            return Err("missing worker configuration".into());
        };
        assert_eq!(configured.agent_id, "proof");
        assert!(
            matches!(configured.session, super::SessionSource::Supplied(session) if session.max_tool_duration.is_some())
        );
        Ok(())
    }

    #[test]
    fn an_expired_or_cancelled_setup_cannot_install_a_late_configuration() -> Result<(), Fault> {
        let target = MemberId(2);
        let mut setups = Setups::default();
        let first = setups.reserve(target, (1000.0, Some(200)), Some(super::Source::Template))?;
        assert_eq!(setups.cancel(target), Some(first));
        let active = setups.reserve(target, (1200.0, Some(30)), Some(super::Source::Lead))?;
        assert!(setups.source(target, first).is_none());
        assert!(matches!(setups.source(target, active), Some(super::Source::Lead)));
        assert_eq!(
            setups.settle((target, first), 1210.0, Outcome::Ready("obsolete"))?,
            Outcome::Stale
        );
        assert_eq!(
            setups.settle((target, active), 1230.0, Outcome::Ready("expired"))?,
            Outcome::Expired
        );
        assert_eq!(
            setups.settle((target, active), 1231.0, Outcome::Ready("obsolete"))?,
            Outcome::Stale
        );
        let latest = setups.reserve(target, (1300.0, Some(30)), None)?;
        assert_eq!(
            setups.settle((target, latest), 1329.99, Outcome::Ready("live"))?,
            Outcome::Ready("live")
        );
        Ok(())
    }
}
