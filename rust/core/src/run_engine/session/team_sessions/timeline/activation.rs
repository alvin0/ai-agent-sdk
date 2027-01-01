//! Why the next run of a member starts. The event of that run tells it.
use super::super::mailbox::{Delivery, Record};
use super::{MemberId, Timeline};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
/// Source of an explicit or automatic wake-up. Application wakes default to Host.
pub enum WakeReason {
    /// A member finished.
    Settlement,
    /// The lead has enough information to assemble a reply.
    Synthesis,
    /// The application requested another run.
    Host,
    /// Delivery of a message with wake-up requested.
    Message,
    /// The application supplied steering.
    Steering,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
/// What started this member run.
pub struct Activation {
    /// Initial request, follow-up, or wake source.
    pub source: ActivationKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Member that sent the input, when known.
    pub sender: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
/// Reason a member started.
pub enum ActivationKind {
    /// First assignment.
    Initial,
    /// Additional input.
    FollowUp,
    #[serde(untagged)]
    /// Received a wake.
    Woken(WakeReason),
}

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn informed(&mut self) {
        self.new_information = true;
    }
    /// A reset gives the member another conversation.
    pub(in crate::run_engine::session::team_sessions) fn converse(&mut self, id: MemberId, conversation: Option<&str>) {
        if let Some(member) = self.members.get_mut(&id) {
            member.conversation_id = conversation.map(str::to_owned);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn woken(&mut self, id: MemberId, reason: WakeReason) {
        self.cause(
            id,
            Activation {
                source: ActivationKind::Woken(reason),
                sender: None,
            },
        );
    }

    pub(super) fn received(&mut self, record: &Record) {
        let Some((&id, member)) = self.members.iter().find(|(_, member)| member.name == record.target()) else {
            return;
        };
        let source = match record.delivery() {
            Delivery::Wakeup => ActivationKind::Woken(WakeReason::Message),
            Delivery::Quiet if member.runs == 0 => ActivationKind::Initial,
            Delivery::Quiet => ActivationKind::FollowUp,
        };
        self.cause(
            id,
            Activation {
                source,
                sender: Some(record.sender().to_owned()),
            },
        );
    }

    /// A report stays the cause of the next run, whatever else comes for the member before it.
    fn cause(&mut self, id: MemberId, activation: Activation) {
        if matches!(activation.source, ActivationKind::Woken(_))
            && let Some(member) = self.members.get_mut(&id)
        {
            member.slot_released = false;
        }
        let report = self
            .activations
            .get(&id)
            .is_some_and(|cause| matches!(cause.source, ActivationKind::Woken(WakeReason::Settlement)));
        if !report {
            self.activations.insert(id, activation);
        }
    }
}
