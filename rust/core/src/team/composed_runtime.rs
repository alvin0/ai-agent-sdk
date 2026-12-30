//! Projection of team control-plane events onto the composed runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Projection {
    Hide,
    Forward,
    Attached,
    Linked,
    Message,
    Run(&'static str),
    Failed,
}

/// How a completed member run updates the outcome shared with observers.
pub enum Settlement {
    /// Read the outcome retained for this member.
    Retained,
    /// Cancellation has a fixed public failure description.
    Cancelled {
        /// Outcome kind in the control plane.
        kind: &'static str,
        /// Terminal status.
        status: &'static str,
        /// Public error message.
        message: &'static str,
    },
}

/// Error code, stage and redacted message of a runtime member operation.
pub const MEMBER_FAILURE: (&str, &str, &str) = (
    "TEAM_MEMBER_RUN_FAILED",
    "team-operation",
    "Runtime team member operation failed",
);

/// Actions required when an observer receives a control-plane event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Observation {
    /// Progress uses acknowledged delivery.
    Progress,
    /// Admit a local address to observation.
    Attach,
    /// Admit a linked address to observation.
    Link,
    /// Retain the accepted input.
    Message,
    /// Note a team-owned wake.
    Start,
    /// Update the published result.
    End,
    /// Publish a failed wake.
    Failure,
    /// A cancelled wake has its own outcome.
    Cancel,
    /// Forward without changing the roster.
    Other,
}

impl Observation {
    /// Classify a protocol event once.
    pub fn from_tag(kind: &str) -> Self {
        match kind {
            "team-progress" => Self::Progress,
            "member-attached" => Self::Attach,
            "member-linked" => Self::Link,
            "message-accepted" => Self::Message,
            "member-run-start" => Self::Start,
            "member-run-end" => Self::End,
            "member-run-error" => Self::Failure,
            "member-run-cancelled" => Self::Cancel,
            _ => Self::Other,
        }
    }

    /// A cancellation is a failed outcome with a distinct status.
    pub const fn settlement(self) -> Option<Settlement> {
        match self {
            Self::Cancel => Some(Settlement::Cancelled {
                kind: "failed",
                status: "cancelled",
                message: "Member run cancelled",
            }),
            Self::Failure | Self::End => Some(Settlement::Retained),
            _ => None,
        }
    }

    /// Only a wakeup delivery schedules a recipient.
    pub fn wakes(delivery: Option<&str>) -> bool {
        delivery == Some("wakeup")
    }
}

#[must_use]
pub fn projection(kind: &str) -> Projection {
    Observation::from_tag(kind).projection()
}
impl Observation {
    /// Select the safe fields for the runtime event.
    pub fn projection(self) -> Projection {
        match self {
            Observation::Progress => Projection::Forward,
            Observation::Attach => Projection::Attached,
            Observation::Link => Projection::Linked,
            Observation::Message => Projection::Message,
            Observation::Start => Projection::Run("member-run-start"),
            Observation::End | Observation::Cancel => Projection::Run("member-run-end"),
            Observation::Failure => Projection::Failed,
            Observation::Other => Projection::Hide,
        }
    }
}
#[must_use]
pub fn close_failure(aborted: bool) -> (&'static str, &'static str) {
    if aborted {
        ("Runtime team close wait was aborted", "TEAM_CLOSE_ABORTED")
    } else {
        ("Runtime team did not close within 30000ms", "TEAM_DISPOSE_TIMEOUT")
    }
}
