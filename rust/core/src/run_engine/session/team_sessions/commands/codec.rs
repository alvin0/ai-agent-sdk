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

pub(super) enum Command {
    Start { member: MemberId, input: Start },
    Resume { member: MemberId, input: Resume },
    Abort { member: MemberId, input: AbortStep },
    WaitTimer { member: MemberId, input: Timer },
    CloseReceipt { member: MemberId, input: Closed },
    RedirectReceipt { member: MemberId, input: Redirected },
    Stale { member: MemberId },
    Refused { member: MemberId, fault: WireFault },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Timer {
    pub(super) effect: EffectId,
    pub(super) stamp: Stamp,
    #[serde(default)]
    pub(super) interrupted: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Closed {
    pub(super) cancellation: super::super::coordinator::closing::CancellationId,
    pub(super) stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Redirected {
    pub(super) receipt: super::super::coordinator::redirects::Cancellation,
    pub(super) stamp: Stamp,
}

impl Command {
    fn from_packet(packet: Packet<'_>, session: &JsonSession) -> Result<Self, WireFault> {
        let Packet {
            kind, member, input, ..
        } = packet;
        let input = input.get();
        Ok(match kind {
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
            | Self::Stale { member } => *member,
        }
    }

    fn check(&self, session: &JsonSession) -> Result<(), Fault> {
        match self {
            Self::Start { .. }
                if session.active.is_some() || session.compaction.is_some() || session.lifecycle_pending.is_some() =>
            {
                Err(Fault::AlreadyStarted)
            }
            Self::RedirectReceipt { member, input } if input.receipt.member != *member => Err(Fault::CompletionOrder),
            Self::Start { .. }
            | Self::WaitTimer { .. }
            | Self::CloseReceipt { .. }
            | Self::RedirectReceipt { .. }
            | Self::Refused { .. }
            | Self::Stale { .. } => Ok(()),
            Self::Resume { .. } | Self::Abort { .. } if session.lifecycle_pending.is_some() => Ok(()),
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
            Self::Abort { input, .. } => session.abort_run_step(input),
            Self::Refused { fault, .. } => Err(fault),
            Self::WaitTimer { .. } | Self::CloseReceipt { .. } | Self::RedirectReceipt { .. } | Self::Stale { .. } => {
                Err(WireFault::Run(Fault::CompletionKind))
            }
        }
    }
}

impl JsonTeamSessions {
    pub(super) fn decode_commands(&self, packets: Vec<Packet<'_>>) -> Result<Vec<Command>, WireFault> {
        let mut seen = BTreeSet::new();
        let mut commands = Vec::with_capacity(packets.len());
        for packet in packets {
            if !seen.insert(packet.member) {
                return Err(WireFault::Run(Fault::CompletionOrder));
            }
            let owned = self
                .0
                .managed
                .as_ref()
                .and_then(|team| team.worker_generation(packet.member))
                .unwrap_or_default();
            if packet.generation != owned {
                commands.push(Command::Stale { member: packet.member });
                continue;
            }
            let member = packet.member;
            let session = self.session(member)?;
            let command = Command::from_packet(packet, session)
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
