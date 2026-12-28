//! Send input to another member. A collaborating team charges a credit of the pair for it.
use super::{LocalResult, SendInput, failure, rendered};
use crate::run_engine::{
    Fault,
    session::{
        Stamp,
        team_sessions::{
            ManagedFault, MemberId, TeamRun,
            coordinator::caller_mail::Answer,
            mailbox::{Delivery, Input},
            worker_setup::barriers::Caller,
        },
    },
    wire::WireFault,
};
use serde_json::json;

pub(super) fn send(
    team: &mut TeamRun,
    (member, call): (MemberId, Caller),
    input: SendInput,
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let refused = |reason| Ok(LocalResult::complete(failure("TOOL_FAILED", reason)));
    let SendInput {
        target,
        message,
        interrupt,
    } = input;
    let managed = team.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let commands_workers = managed.worker_input_allowed(member);
    let Some(recipient) = managed.address(target) else {
        let kind = if managed.collaborating() && commands_workers {
            "collaboration member"
        } else {
            "worker"
        };
        return refused(format!("unknown {kind} '{target}'"));
    };
    let worker_route = recipient != MemberId::LEAD && commands_workers;
    if worker_route && interrupt && managed.worker_inputs_protected() {
        let refusal = json!({"target":target,"accepted":false,"error":"The host protects unfinished work."});
        return rendered(refusal).map(LocalResult::complete);
    }
    let answer = Answer::Accepted(target.into());
    if managed.collaborating() {
        if !(worker_route && interrupt) {
            return team.peer_message((member, call), (target, message, answer), stamp);
        }
        if let Some(refusal) = team.reserve_peer((member, target), stamp)? {
            return Ok(LocalResult::complete(refusal));
        }
    } else if !worker_route && managed.sends_through_host() {
        return managed.stage_tool_message((member, call), (target, message, Delivery::Quiet), answer);
    }
    let sent = if worker_route {
        team.accept_model_input((member, recipient), (message.into(), interrupt), stamp)
    } else {
        team.model_local_message(
            (member, target),
            (Input::Text(message.into()), Delivery::Quiet, false),
            stamp,
        )
        .map(|_| ())
    };
    match sent {
        Ok(()) => answer.outcome(Ok(json!(null))).map(LocalResult::complete),
        Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => refused(message),
        Err(ManagedFault::Wire(WireFault::Run(Fault::Finished))) => refused("Agent team is closed".into()),
        Err(error) => Err(error),
    }
}
