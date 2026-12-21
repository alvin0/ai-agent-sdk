//! Run-level usage and delivery decisions.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum UsagePlan {
    Keep = 0,
    Estimate = 1,
    Require = 2,
    Warn = 3,
    CheckBudget = 4,
}

/// Choose the action after the host has retained all provider evidence.
#[must_use]
pub fn model_usage_plan(policy: &str, incomplete: bool, cumulative_budget: bool) -> UsagePlan {
    if !incomplete {
        return UsagePlan::Keep;
    }
    match policy {
        "estimate" => UsagePlan::Estimate,
        "fail" => UsagePlan::Require,
        "warn" if cumulative_budget => UsagePlan::CheckBudget,
        _ => UsagePlan::Warn,
    }
}

/// A diagnostic that must be inserted before the provider's evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageDiagnostic {
    Required,
    Missing,
}

impl UsageDiagnostic {
    pub fn code(self) -> &'static str {
        match self {
            Self::Required => "USAGE_REQUIRED",
            Self::Missing => "USAGE_MISSING",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Required => "provider usage is required by the configured run policy",
            Self::Missing => "model call completed without authoritative provider usage",
        }
    }
}

pub fn usage_diagnostic(action: f64, already_missing: bool) -> Option<UsageDiagnostic> {
    match action {
        0.0 | 1.0 => None,
        2.0 => Some(UsageDiagnostic::Required),
        _ if already_missing => None,
        _ => Some(UsageDiagnostic::Missing),
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum Boundary {
    None = 0,
    LocalDurable = 1,
    RemoteAcknowledged = 2,
}

impl Boundary {
    #[must_use]
    pub fn from_rank(rank: f64) -> Self {
        match rank {
            1.0 => Self::LocalDurable,
            2.0 => Self::RemoteAcknowledged,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DeliveryPlan {
    pub required: Boundary,
    pub complete: bool,
}

impl DeliveryPlan {
    /// The two low bits encode the required boundary. Bit two means complete.
    #[must_use]
    pub fn encode(self) -> u8 {
        self.required as u8 | (u8::from(self.complete) << 2)
    }
}

/// Derive the effective required boundary and report completion.
#[must_use]
pub fn delivery_plan(reached: Boundary, operational: bool, rejected: f64, pending: f64) -> DeliveryPlan {
    let required = if operational {
        Boundary::None
    } else {
        reached.max(Boundary::LocalDurable)
    };
    DeliveryPlan {
        required,
        complete: rejected == 0.0 && pending == 0.0 && reached >= required,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum TerminalDelivery {
    Accepted = 0,
    Failed = 1,
    AuditFailed = 2,
}

/// A terminal checkpoint must have durable acceptance. Failure stops an audit
/// run even when other observation events reached the required boundary.
#[must_use]
pub fn terminal_delivery(accepted: bool, durable: bool, audit: bool) -> TerminalDelivery {
    match (accepted && durable, audit) {
        (true, _) => TerminalDelivery::Accepted,
        (false, true) => TerminalDelivery::AuditFailed,
        (false, false) => TerminalDelivery::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::{Boundary, TerminalDelivery, UsagePlan, delivery_plan, model_usage_plan, terminal_delivery};

    #[test]
    fn chooses_usage_action_only_for_incomplete_provider_coverage() {
        assert_eq!(model_usage_plan("fail", false, true), UsagePlan::Keep);
        assert_eq!(model_usage_plan("estimate", true, false), UsagePlan::Estimate);
        assert_eq!(model_usage_plan("fail", true, false), UsagePlan::Require);
        assert_eq!(model_usage_plan("warn", true, false), UsagePlan::Warn);
        assert_eq!(model_usage_plan("warn", true, true), UsagePlan::CheckBudget);
    }

    #[test]
    fn requires_a_boundary_and_zero_rejected_or_pending_operations() {
        use Boundary::{LocalDurable, None, RemoteAcknowledged};
        assert_eq!(delivery_plan(RemoteAcknowledged, false, 0.0, 0.0).encode(), 6);
        assert_eq!(delivery_plan(LocalDurable, false, 0.0, 1.0).encode(), 1);
        assert_eq!(delivery_plan(LocalDurable, false, 1.0, 0.0).encode(), 1);
        assert_eq!(delivery_plan(None, false, 0.0, 0.0).encode(), 1);
        assert_eq!(delivery_plan(None, true, -0.0, 0.0).encode(), 4);
    }

    #[test]
    fn treats_only_durably_accepted_checkpoints_as_successful() {
        assert_eq!(terminal_delivery(true, false, false), TerminalDelivery::Failed);
        assert_eq!(terminal_delivery(true, false, true), TerminalDelivery::AuditFailed);
        assert_eq!(terminal_delivery(false, true, true), TerminalDelivery::AuditFailed);
        assert_eq!(terminal_delivery(true, true, true), TerminalDelivery::Accepted);
    }
}
