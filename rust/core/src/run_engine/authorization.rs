//! Ordered authorization and argument revision. The host retains parsed tool values.
mod convert;
use super::{protocol::loose, tool_batch::HostValueId};
use crate::permission::grant::{self, BrokerAction, Grant, Ruling};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PolicyId(pub(super) u32);

/// The origin of a tool denial.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// A lifecycle or permission hook.
    Hook,
    /// A tool interceptor. The default for an unspecified policy.
    Interceptor,
    /// The configured broker or the absence of a required approver.
    Approver,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Before {
    Allow,
    Deny {
        reason: String,
        by: Option<Source>,
    },
    /// The host can keep the answer of a callback. A getter can give each reader
    /// another reason, so each reader asks the host again.
    Ask {
        reason: Option<String>,
        kept: bool,
    },
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeforeFields {
    kind: Value,
    reason: Value,
    by: Value,
    kept: Value,
}

/// Only the exact words `deny` and `ask` hold a call back.
impl<'de> Deserialize<'de> for Before {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let fields: BeforeFields = loose::fields(decoder)?;
        let reason = || match &fields.reason {
            Value::Null => Ok(None),
            Value::String(text) => Ok(Some(text.clone())),
            _ => Err(D::Error::custom("the reason of a tool decision must be a string")),
        };
        Ok(match fields.kind.as_str() {
            Some("deny") => {
                let by = serde_json::from_value(fields.by.clone()).ok();
                Self::Deny {
                    reason: reason()?.unwrap_or_else(|| denied_by(by.unwrap_or(Source::Interceptor)).into()),
                    by,
                }
            }
            Some("ask") => Self::Ask {
                reason: reason()?,
                kept: fields.kept == Value::Bool(true),
            },
            _ => Self::Allow,
        })
    }
}

/// The reason of a denial that states none.
fn denied_by(source: Source) -> &'static str {
    grant::denied_by_hook(source == Source::Hook)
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
    /// The host keeps the answer until the new arguments passed their review.
    #[serde(default)]
    pub(super) deferred: bool,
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
    /// Ask the host if the answer that replaced the arguments allows the call.
    Confirm,
    /// Ask the host for the reason that it keeps.
    Reason,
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
    InvalidApproval(&'static str),
}

enum State {
    Ready,
    Before,
    Permission,
    /// The answer that replaced the arguments, unless the host still has it.
    Review(Option<Answer>),
    Confirm,
    Reason,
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
    kept: bool,
    broker: bool,
    notify_denial: bool,
    hook_permission: bool,
    grant: Grant,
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
            kept: false,
            broker,
            notify_denial,
            hook_permission: false,
            grant: Grant::default(),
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
            (State::Before, Before::Ask { reason, kept }) => {
                self.reason = reason;
                self.kept = kept;
                Ok(self.next_permission())
            }
            (State::Before, Before::Allow) => Ok(self.allow()),
            (State::Review(Some(answer)), Before::Allow | Before::Ask { .. }) => {
                self.grant.confirm((*answer).into());
                Ok(self.next_permission())
            }
            (State::Review(None), Before::Allow | Before::Ask { .. }) => {
                self.state = State::Confirm;
                Ok(Effect::Confirm)
            }
            _ => Err(Fault::UnexpectedCompletion),
        }
    }

    pub(super) fn permission(&mut self, reply: Permission) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Permission | State::Confirm) {
            return Err(Fault::UnexpectedCompletion);
        }
        let action = self
            .grant
            .consider(|| Ok(reply.decision.into()), || Ok::<_, Fault>(reply.updated_args))?;
        match action {
            Ruling::Deny => {
                let source = reply.by.unwrap_or(Source::Interceptor);
                Ok(self.deny(reply.reason.unwrap_or_else(|| denied_by(source).to_owned()), source))
            }
            Ruling::Abort => {
                self.state = State::Finished;
                Ok(Effect::Withdrawn {
                    reason: reply.reason.unwrap_or_else(|| grant::CANCELLED.to_owned()),
                })
            }
            Ruling::Review(args) => {
                self.args = args;
                self.state = State::Review((!reply.deferred).then_some(reply.decision));
                Ok(Effect::Before { args, revision: true })
            }
            Ruling::Continue => Ok(self.next_permission()),
        }
    }

    /// No approver is configured. The host read the reason that it keeps.
    pub(super) fn explained(&mut self, reason: Option<String>) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Reason) {
            return Err(Fault::UnexpectedCompletion);
        }
        Ok(self.unapproved(reason))
    }

    pub(super) fn broker(&mut self, answer: BrokerAnswer, reason: Option<String>) -> Result<Effect, Fault> {
        if !matches!(self.state, State::Broker) {
            return Err(Fault::UnexpectedCompletion);
        }
        Ok(match grant::settle_broker(answer.into()) {
            BrokerAction::Allow => self.allow(),
            BrokerAction::Deny { prefix, suffix } => {
                let reason = reason
                    .or_else(|| self.reason.clone())
                    .unwrap_or_else(|| format!("{prefix}{}{suffix}", self.name));
                self.deny(reason, Source::Approver)
            }
            BrokerAction::Abort(message) => {
                self.state = State::Finished;
                Effect::Withdrawn {
                    reason: message.to_owned(),
                }
            }
            BrokerAction::Invalid(message) => {
                self.state = State::Finished;
                Effect::InvalidApproval(message)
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
        if self.grant.allowed() {
            return self.allow();
        }
        if self.broker {
            self.state = State::Broker;
            return Effect::Broker {
                args: self.args,
                reason: self.reason.clone(),
            };
        }
        if self.kept {
            self.state = State::Reason;
            return Effect::Reason;
        }
        let reason = self.reason.take();
        self.unapproved(reason)
    }

    fn unapproved(&mut self, reason: Option<String>) -> Effect {
        let reason = reason.unwrap_or_else(|| grant::NO_APPROVER.to_owned());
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
mod tests;
