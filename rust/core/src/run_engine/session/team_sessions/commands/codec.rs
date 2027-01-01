//! Decode and validate one command per member before applying the batch. A
//! reply that Rust cannot read refuses the command of its member alone.
use super::{JsonSession, JsonTeamSessions, MemberId};
use crate::run_engine::{
    Fault, RunEvents, Step,
    protocol::EffectId,
    session::{AbortStep, Resume, Stamp, Start, decode::protected_resume, managed_members::Generation},
    wire::WireFault,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Start,
    Resume,
    Abort,
    WaitTimer,
    CloseReceipt,
    RedirectReceipt,
    Detach,
    Transfer,
    Observe,
    FailStart,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Packet<'a> {
    kind: Action,
    member: MemberId,
    #[serde(default)]
    generation: Generation,
    #[serde(borrow)]
    input: &'a RawValue,
}

pub(in crate::run_engine::session::team_sessions) enum Command {
    Start {
        member: MemberId,
        input: Start,
    },
    Resume {
        member: MemberId,
        input: Resume,
    },
    Abort {
        member: MemberId,
        input: AbortStep,
    },
    WaitTimer {
        member: MemberId,
        input: Timer,
    },
    CloseReceipt {
        member: MemberId,
        input: Closed,
    },
    RedirectReceipt {
        member: MemberId,
        input: Redirected,
    },
    Observe {
        member: MemberId,
        delivered: Option<(Stamp, Option<String>)>,
    },
    FailStart {
        member: MemberId,
        input: StartFailure,
    },
    Stale {
        member: MemberId,
    },
    Detach {
        member: MemberId,
        stamp: Stamp,
        transfer: bool,
    },
    Refused {
        member: MemberId,
        fault: WireFault,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct Timer {
    pub(in crate::run_engine::session::team_sessions) effect: EffectId,
    pub(in crate::run_engine::session::team_sessions) stamp: Stamp,
    #[serde(default)]
    pub(in crate::run_engine::session::team_sessions) interrupted: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct StartFailure {
    pub(super) message: String,
    pub(super) stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct Closed {
    pub(in crate::run_engine::session::team_sessions) cancellation: super::super::coordinator::closing::CancellationId,
    pub(in crate::run_engine::session::team_sessions) stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct Redirected {
    pub(in crate::run_engine::session::team_sessions) receipt: super::super::coordinator::redirects::Cancellation,
    pub(in crate::run_engine::session::team_sessions) stamp: Stamp,
}

impl Command {
    fn from_packet(packet: Packet<'_>, session: &JsonSession) -> Result<Self, WireFault> {
        let Packet {
            kind, member, input, ..
        } = packet;
        let input = input.get();
        Ok(match kind {
            Action::Observe => Self::Observe {
                member,
                delivered: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::FailStart => Self::FailStart {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::Detach | Action::Transfer => Self::Detach {
                transfer: matches!(kind, Action::Transfer),
                member,
                stamp: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::Start => Self::Start {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::Resume => Self::Resume {
                member,
                input: protected_resume(input, session.expected())?,
            },
            Action::Abort => Self::Abort {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::WaitTimer => Self::WaitTimer {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::CloseReceipt => Self::CloseReceipt {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
            Action::RedirectReceipt => Self::RedirectReceipt {
                member,
                input: serde_json::from_str(input).map_err(WireFault::Input)?,
            },
        })
    }

    pub(super) const fn member(&self) -> MemberId {
        match self {
            Self::Start { member, .. }
            | Self::Resume { member, .. }
            | Self::Abort { member, .. }
            | Self::WaitTimer { member, .. }
            | Self::CloseReceipt { member, .. }
            | Self::RedirectReceipt { member, .. }
            | Self::Refused { member, .. }
            | Self::Observe { member, .. }
            | Self::FailStart { member, .. }
            | Self::Detach { member, .. }
            | Self::Stale { member } => *member,
        }
    }

    fn check(&self, session: &JsonSession) -> Result<(), Fault> {
        match self {
            Self::Start { .. } if session.active.is_some() || session.compaction.is_some() || session.admitting() => {
                Err(Fault::AlreadyStarted)
            }
            Self::RedirectReceipt { member, input } if input.receipt.member != *member => Err(Fault::CompletionOrder),
            Self::Start { .. }
            | Self::WaitTimer { .. }
            | Self::CloseReceipt { .. }
            | Self::RedirectReceipt { .. }
            | Self::Refused { .. }
            | Self::Observe { .. }
            | Self::FailStart { .. }
            | Self::Detach { .. }
            | Self::Stale { .. } => Ok(()),
            Self::Resume { .. } | Self::Abort { .. } if session.admitting() => Ok(()),
            Self::Resume { input, .. } if input.observation.is_some() => {
                if session
                    .active
                    .as_ref()
                    .and_then(|active| active.observation.as_ref())
                    .is_some_and(|run| run.paused())
                {
                    Ok(())
                } else {
                    Err(Fault::CompletionOrder)
                }
            }
            Self::Resume { input, .. } if input.estimated_usage.is_some() => session
                .active
                .as_ref()
                .and_then(|a| a.pending_usage.as_ref())
                .map(|_| ())
                .ok_or(Fault::CompletionOrder),
            Self::Resume { input, .. } => session
                .active
                .as_ref()
                .ok_or(Fault::Finished)?
                .run
                .validate(&input.replies),
            Self::Abort { .. } => session.active.as_ref().map(|_| ()).ok_or(Fault::Finished),
        }
    }

    pub(super) fn apply(self, session: &mut JsonSession, queue: Option<RunEvents>) -> Result<(Step, Stamp), WireFault> {
        match self {
            Self::Start { input, .. } => session.open_run(input, queue),
            Self::Resume { input, .. } => session.resume_run_step(input),
            Self::Abort { input, .. } => session.end_aborted_run(input),
            Self::Refused { fault, .. } => Err(fault),
            Self::Observe { .. }
            | Self::FailStart { .. }
            | Self::Detach { .. }
            | Self::WaitTimer { .. }
            | Self::CloseReceipt { .. }
            | Self::RedirectReceipt { .. }
            | Self::Stale { .. } => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }
}

/// Identify a potentially stale command before interpreting its contents.
pub(in crate::run_engine::session::team_sessions) trait Incoming {
    fn member(&self) -> MemberId;
    fn generation(&self) -> Option<Generation>;
    fn decode(self, session: &JsonSession) -> Result<Command, WireFault>;
}

impl Incoming for Packet<'_> {
    fn member(&self) -> MemberId {
        self.member
    }
    fn generation(&self) -> Option<Generation> {
        (!matches!(self.kind, Action::Detach | Action::Transfer)).then_some(self.generation)
    }
    fn decode(self, session: &JsonSession) -> Result<Command, WireFault> {
        Command::from_packet(self, session)
    }
}

impl JsonTeamSessions {
    pub(in crate::run_engine::session::team_sessions) fn decode_commands(
        &self,
        packets: Vec<impl Incoming>,
    ) -> Result<Vec<Command>, WireFault> {
        let mut seen = BTreeSet::new();
        let mut commands = Vec::with_capacity(packets.len());
        for packet in packets {
            let member = packet.member();
            if !seen.insert(member) {
                return Err(WireFault::Run(Fault::CompletionOrder));
            }
            let owned = self
                .0
                .managed
                .as_ref()
                .and_then(|team| team.worker_generation(member))
                .unwrap_or_default();
            if packet.generation().is_some_and(|received| received != owned) {
                commands.push(Command::Stale { member });
                continue;
            }
            let session = self.session(member)?;
            let command = packet
                .decode(session)
                .and_then(|command| command.check(session).map(|()| command).map_err(WireFault::Run))
                .unwrap_or_else(|fault| Command::Refused { member, fault });
            if matches!(command, Command::Start { .. })
                && let Some(managed) = self.0.managed.as_ref()
            {
                managed.check_start(command.member()).map_err(WireFault::Run)?;
            }
            commands.push(command);
        }
        Ok(commands)
    }
}
