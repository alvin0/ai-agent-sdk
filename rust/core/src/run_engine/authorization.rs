//! Ordered authorization and argument revision. The host retains parsed tool values.
use super::tool_batch::HostValueId;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PolicyId(pub(super) u32);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Hook,
    Interceptor,
    Approver,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Before {
    Allow,
    Deny { reason: String, by: Option<Source> },
    Ask { reason: Option<String> },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Answer {
    Allow,
    Deny,
    Abort,
    #[default]
    #[serde(other)]
    Abstain,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permission {
    #[serde(default)]
    pub(super) decision: Answer,
    pub(super) reason: Option<String>,
    pub(super) by: Option<Source>,
    pub(super) updated_args: Option<HostValueId>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrokerAnswer {
    Allow,
    Deny,
    Abort,
    #[serde(other)]
    Invalid,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(super) enum Effect {
    Before {
        args: HostValueId,
        revision: bool,
    },
    HookPermission {
        args: HostValueId,
        reason: Option<String>,
    },
    Permission {
        policy: PolicyId,
        args: HostValueId,
        reason: Option<String>,
    },
    Broker {
        args: HostValueId,
        reason: Option<String>,
    },
    NotifyDenied {
        args: HostValueId,
        reason: String,
        by: Source,
    },
    Allowed {
        args: HostValueId,
    },
    Declined {
        reason: String,
    },
    Withdrawn {
        reason: String,
    },
    InvalidApproval,
}

enum State {
    Ready,
    Before,
    Permission,
    Review(Answer),
    Broker,
    Notice(String),
    Finished,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    UnexpectedCompletion,
}

pub(super) struct Authorization {
    state: State,
    name: String,
    args: HostValueId,
    policies: VecDeque<PolicyId>,
    reason: Option<String>,
    broker: bool,
    notify_denial: bool,
    hook_permission: bool,
    allowed: bool,
}

impl Authorization {
    pub(super) fn new(
        name: String,
        args: HostValueId,
        policies: Vec<PolicyId>,
        (broker, notify_denial): (bool, bool),
    ) -> Self {
        Self {
            state: State::Ready,
            name,
            args,
            policies: policies.into(),
            reason: None,
            broker,
            notify_denial,
            hook_permission: false,
            allowed: false,
        }
    }

    pub(super) fn replace_from_before(&mut self, args: HostValueId) -> Result<(), Fault> {
        if !matches!(self.state, State::Before) {
            return Err(Fault::UnexpectedCompletion);
        }
        self.args = args;
        Ok(())
    }

    pub(super) const fn arguments(&self) -> HostValueId {
        self.args
    }

    pub(super) fn start(&mut self) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Ready) {
            return Err(Fault::UnexpectedCompletion);
        }
        self.state = State::Before;
        Ok(Effect::Before {
            args: self.args,
            revision: false,
        })
    }

    pub(super) fn before(&mut self, decision: Before) -> Result<Effect, Fault> {
        match (&self.state, decision) {
            (State::Before | State::Review(_), Before::Deny { reason, by }) => {
                Ok(self.deny(reason, by.unwrap_or(Source::Interceptor)))
            }
            (State::Before, Before::Ask { reason }) => {
                self.reason = reason;
                Ok(self.next_permission())
            }
            (State::Before, Before::Allow) => Ok(self.allow()),
            (State::Review(answer), Before::Allow | Before::Ask { .. }) => {
                self.allowed = *answer == Answer::Allow;
                Ok(self.next_permission())
            }
            _ => Err(Fault::UnexpectedCompletion),
        }
    }

    pub(super) fn permission(&mut self, reply: Permission) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Permission) {
            return Err(Fault::UnexpectedCompletion);
        }
        match reply.decision {
            Answer::Deny => {
                let source = reply.by.unwrap_or(Source::Interceptor);
                let fallback = if source == Source::Hook {
                    "permission denied by hook"
                } else {
                    "permission denied"
                };
                return Ok(self.deny(reply.reason.unwrap_or_else(|| fallback.to_owned()), source));
            }
            Answer::Abort => {
                self.state = State::Finished;
                let reason = reply.reason.unwrap_or_else(|| "permission aborted by hook".to_owned());
                return Ok(Effect::Withdrawn { reason });
            }
            Answer::Allow | Answer::Abstain => {}
        }
        if let Some(args) = reply.updated_args {
            self.args = args;
            self.state = State::Review(reply.decision);
            self.allowed = false;
            return Ok(Effect::Before { args, revision: true });
        }
        self.allowed |= reply.decision == Answer::Allow;
        Ok(self.next_permission())
    }

    pub(super) fn broker(&mut self, answer: BrokerAnswer) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Broker) {
            return Err(Fault::UnexpectedCompletion);
        }
        Ok(match answer {
            BrokerAnswer::Allow => self.allow(),
            BrokerAnswer::Deny => {
                let reason = self
                    .reason
                    .clone()
                    .unwrap_or_else(|| format!("the call to \"{}\" was not approved", self.name));
                self.deny(reason, Source::Approver)
            }
            BrokerAnswer::Abort => {
                self.state = State::Finished;
                Effect::Withdrawn {
                    reason: "the turn was withdrawn while awaiting approval".to_owned(),
                }
            }
            BrokerAnswer::Invalid => {
                self.state = State::Finished;
                Effect::InvalidApproval
            }
        })
    }

    pub(super) fn notified(&mut self) -> Result<Effect, Fault> {
        match std::mem::replace(&mut self.state, State::Finished) {
            State::Notice(reason) => Ok(Effect::Declined { reason }),
            state => {
                self.state = state;
                Err(Fault::UnexpectedCompletion)
            }
        }
    }

    pub(super) fn register_hooks(&mut self, (permission, denied): (bool, bool)) {
        self.hook_permission = permission;
        self.notify_denial |= denied;
    }

    fn next_permission(&mut self) -> Effect {
        if std::mem::take(&mut self.hook_permission) {
            self.state = State::Permission;
            return Effect::HookPermission {
                args: self.args,
                reason: self.reason.clone(),
            };
        }
        if let Some(policy) = self.policies.pop_front() {
            self.state = State::Permission;
            return Effect::Permission {
                policy,
                args: self.args,
                reason: self.reason.clone(),
            };
        }
        if self.allowed {
            return self.allow();
        }
        if self.broker {
            self.state = State::Broker;
            return Effect::Broker {
                args: self.args,
                reason: self.reason.clone(),
            };
        }
        let reason = self
            .reason
            .clone()
            .unwrap_or_else(|| "this tool requires approval, and no approver is configured".to_owned());
        self.deny(reason, Source::Approver)
    }

    fn allow(&mut self) -> Effect {
        self.state = State::Finished;
        Effect::Allowed { args: self.args }
    }

    fn deny(&mut self, reason: String, by: Source) -> Effect {
        if self.notify_denial {
            self.state = State::Notice(reason.clone());
            Effect::NotifyDenied {
                args: self.args,
                reason,
                by,
            }
        } else {
            self.state = State::Finished;
            Effect::Declined { reason }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Answer, Authorization, Before, BrokerAnswer, Effect, Fault, Permission, PolicyId, Source};
    use crate::run_engine::tool_batch::HostValueId;

    fn args(id: u32) -> Result<HostValueId, Fault> {
        serde_json::from_value(serde_json::json!(id)).map_err(|_| Fault::UnexpectedCompletion)
    }

    fn permission(decision: Answer, updated_args: Option<HostValueId>) -> Permission {
        Permission {
            decision,
            updated_args,
            reason: None,
            by: None,
        }
    }

    fn request_with_prior_approval(original: HostValueId) -> Result<Authorization, Fault> {
        let mut call = Authorization::new("lookup".into(), original, vec![PolicyId(0), PolicyId(1)], (true, true));
        assert!(matches!(call.start()?, Effect::Before { revision: false, .. }));
        assert!(matches!(
            call.before(Before::Ask { reason: None })?,
            Effect::Permission {
                policy: PolicyId(0),
                ..
            }
        ));
        assert!(matches!(
            call.permission(permission(Answer::Allow, None))?,
            Effect::Permission {
                policy: PolicyId(1),
                ..
            }
        ));
        Ok(call)
    }

    #[test]
    fn revisions_revoke_an_earlier_approval_and_are_reviewed_before_broker() -> Result<(), Fault> {
        let mut call = request_with_prior_approval(args(1)?)?;
        let candidate = args(2)?;
        assert!(matches!(
            call.permission(permission(Answer::Abstain, Some(candidate)))?,
            Effect::Before {
                revision: true,
                args: revised
            } if revised == candidate
        ));
        assert!(matches!(
            call.before(Before::Allow)?,
            Effect::Broker { args: revised, .. } if revised == candidate
        ));
        assert!(matches!(
            call.broker(BrokerAnswer::Deny)?,
            Effect::NotifyDenied {
                by: Source::Approver,
                ..
            }
        ));
        assert!(matches!(call.notified()?, Effect::Declined { .. }));
        assert!(matches!(call.notified(), Err(Fault::UnexpectedCompletion)));
        Ok(())
    }
}
