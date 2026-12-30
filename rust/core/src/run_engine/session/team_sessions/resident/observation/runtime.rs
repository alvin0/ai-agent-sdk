//! The runtime view omits message bodies, responses and caller error text.
use super::{AgentTeamEvent, TeamProgressEvent};
use crate::run_engine::agent::Coverage;
use crate::team::composed_runtime::{MEMBER_FAILURE, Observation, Projection};

/// Redacted failure of a team operation. Provider billing is tracked separately.
#[derive(Clone, Copy, Debug)]
pub struct TeamOperationFailure {
    /// Stable identifier for failures of a team-owned run.
    pub code: &'static str,
    /// The operation that failed.
    pub stage: &'static str,
    /// Generic description without provider output or application data.
    pub message: &'static str,
    /// Not applicable to the team operation itself.
    pub usage_coverage: Coverage,
    /// Zero for the team operation itself.
    pub possibly_billed_attempts_without_usage: u32,
}

/// A support-safe view of the event delivered to the team observer.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum RuntimeAgentTeamEvent<'a> {
    /// A progress publication.
    Progress(&'a TeamProgressEvent),
    /// A local member joined, identified by its address.
    MemberAttached(&'a str),
    /// A remote member joined, identified by address and protocol.
    MemberLinked(&'a str, &'a str),
    /// Accepted message identity and target, without content.
    MessageAccepted {
        /// Message identity in the mailbox.
        message_id: &'a str,
        /// Address of the recipient.
        target: &'a str,
    },
    /// A team-owned run began.
    MemberRunStart(&'a str),
    /// A team-owned run ended, including cancellation.
    MemberRunEnd(&'a str),
    /// A team-owned run failed.
    MemberRunError(&'a str, TeamOperationFailure),
    /// The team closed, identified by its id.
    TeamClosed(&'a str),
}

impl AgentTeamEvent {
    /// Project this event for runtime observers. Internal timeline events are omitted.
    pub fn runtime(&self) -> Option<RuntimeAgentTeamEvent<'_>> {
        Some(match self {
            Self::Progress(row) => RuntimeAgentTeamEvent::Progress(row),
            Self::MemberLinked(row) => RuntimeAgentTeamEvent::MemberLinked(&row.name, &row.protocol),
            Self::MemberAttached(row) => RuntimeAgentTeamEvent::MemberAttached(&row.name),
            Self::MessageAccepted(row) => RuntimeAgentTeamEvent::MessageAccepted {
                message_id: &row.id,
                target: &row.target,
            },
            Self::MemberRunStart(name) => run(name, Observation::Start)?,
            Self::MemberRunEnd(name, _) => run(name, Observation::End)?,
            Self::MemberRunCancelled(name) => run(name, Observation::Cancel)?,
            Self::MemberRunError(name, _) => run(name, Observation::Failure)?,
            Self::TeamDisposed(id) => RuntimeAgentTeamEvent::TeamClosed(id),
            Self::Timeline(_) => return None,
        })
    }
}

fn run(name: &str, kind: Observation) -> Option<RuntimeAgentTeamEvent<'_>> {
    match kind.projection() {
        Projection::Run("member-run-start") => Some(RuntimeAgentTeamEvent::MemberRunStart(name)),
        Projection::Run(_) => Some(RuntimeAgentTeamEvent::MemberRunEnd(name)),
        Projection::Failed => Some(RuntimeAgentTeamEvent::MemberRunError(
            name,
            TeamOperationFailure {
                code: MEMBER_FAILURE.0,
                stage: MEMBER_FAILURE.1,
                message: MEMBER_FAILURE.2,
                usage_coverage: Coverage::NotApplicable,
                possibly_billed_attempts_without_usage: 0,
            },
        )),
        _ => None,
    }
}
