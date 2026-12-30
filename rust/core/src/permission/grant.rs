//! A grant applies only to the arguments reviewed by every policy so far.
use crate::permission::ApprovalPolicy;

pub(crate) const NO_APPROVER: &str = "this tool requires approval, and no approver is configured";
pub(crate) const WITHDRAWN: &str = "the turn was withdrawn while awaiting approval";
pub(crate) const CANCELLED: &str = "permission aborted by hook";
pub(crate) const INVALID: &str = "invalid approval decision";

pub(crate) fn denied_by_hook(hook: bool) -> &'static str {
    if hook {
        "permission denied by hook"
    } else {
        "permission denied"
    }
}

#[derive(Default)]
pub(crate) struct Grant(bool);

pub(crate) enum Ruling<T> {
    Deny,
    Abort,
    Review(T),
    Continue,
}

impl Grant {
    /// A host may hold a live callback answer whose getters change during revalidation.
    pub(crate) fn consider<T, E>(
        &mut self,
        mut decision: impl FnMut() -> Result<ApprovalPolicy, E>,
        replacement: impl FnOnce() -> Result<Option<T>, E>,
    ) -> Result<Ruling<T>, E> {
        if decision()? == ApprovalPolicy::Deny {
            return Ok(Ruling::Deny);
        }
        if decision()? == ApprovalPolicy::Abort {
            return Ok(Ruling::Abort);
        }
        if let Some(args) = replacement()? {
            self.0 = false;
            return Ok(Ruling::Review(args));
        }
        self.confirm(decision()?);
        Ok(Ruling::Continue)
    }

    pub(crate) fn confirm(&mut self, decision: ApprovalPolicy) {
        self.0 |= decision == ApprovalPolicy::Allow;
    }

    pub(crate) fn allowed(&self) -> bool {
        self.0
    }
}

pub(crate) enum BrokerAction {
    Allow,
    Deny { prefix: &'static str, suffix: &'static str },
    Abort(&'static str),
    Invalid(&'static str),
}

pub(crate) fn settle_broker(answer: ApprovalPolicy) -> BrokerAction {
    match answer {
        ApprovalPolicy::Allow => BrokerAction::Allow,
        ApprovalPolicy::Deny => BrokerAction::Deny {
            prefix: "the call to \"",
            suffix: "\" was not approved",
        },
        ApprovalPolicy::Abort => BrokerAction::Abort(WITHDRAWN),
        ApprovalPolicy::Invalid => BrokerAction::Invalid(INVALID),
    }
}
