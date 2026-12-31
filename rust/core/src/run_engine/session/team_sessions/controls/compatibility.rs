//! Legacy control arguments and return shapes backed by the owned coordinator.
use super::super::coordinator::{caller_mail::Answer, closing::CloseMode};
use super::{
    Caller, Delivery, Fault, Input, JsonSession, LocalResult, ManagedFault, MemberId, Stamp, TeamRun, Tool,
    ToolOutcome, failure, indented, invalid, read_arguments,
};
use crate::{run_engine::wire::WireFault, team::managed_catalog::Surface};

pub(super) fn roster(
    team: &TeamRun,
    (member, session): (MemberId, &JsonSession),
    arguments: &str,
) -> Result<ToolOutcome, ManagedFault> {
    let raw = match read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => {
            return Ok(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            });
        }
    };
    if let Err(message) = check_roster(&raw) {
        return Ok(invalid(message));
    }
    indented(team.model_roster(member, session)?)
}

pub(in crate::run_engine::session::team_sessions) fn check_roster(raw: &serde_json::Value) -> Result<(), &'static str> {
    match raw.as_object() {
        None => Err("list_agents arguments must be an object"),
        Some(fields) if !fields.is_empty() => Err("list_agents takes no arguments"),
        Some(_) => Ok(()),
    }
}

pub(in crate::run_engine::session::team_sessions) fn message_input(
    raw: &serde_json::Value,
) -> Result<(&str, &str), String> {
    let fields = raw.as_object().ok_or("A2A tool arguments must be an object")?;
    if !fields
        .keys()
        .all(|field| matches!(field.as_str(), "target" | "message"))
    {
        return Err("A2A tool arguments contain unknown fields".into());
    }
    let target = super::required_text(fields.get("target"), "A2A member name")?;
    crate::team::validate_member_name(target, "A2A member name").map_err(|error| error.message)?;
    Ok((target, super::required_text(fields.get("message"), "message")?))
}

pub(super) fn message(
    team: &mut TeamRun,
    (member, call): (MemberId, Caller),
    (tool, arguments, host): (Tool, &str, bool),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let raw = match read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => return Ok(LocalResult::complete(super::unread(error))),
    };
    // A message of the host costs a credit before anybody checks its text.
    let text = |key| raw.get(key).and_then(serde_json::Value::as_str);
    let texts = text("target").zip(text("message")).filter(|_| host);
    let (target, message) = match texts.map_or_else(|| message_input(&raw), Ok) {
        Ok(input) => input,
        Err(message) => return Ok(LocalResult::complete(invalid(&message))),
    };
    deliver(team, (member, call), (tool, target, message), stamp)
}

pub(super) fn deliver(
    team: &mut TeamRun,
    (member, call): (MemberId, Caller),
    (tool, target, message): (Tool, &str, &str),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    if team.managed.as_ref().is_some_and(|owner| owner.collaborating()) {
        return team.peer_message((member, call), (target, message, Answer::Receipt), stamp);
    }
    let delivery = if tool == Tool::Followup {
        Delivery::Wakeup
    } else {
        Delivery::Quiet
    };
    if let Some(owner) = team.managed.as_mut().filter(|owner| owner.external_member(target)) {
        return owner.stage_tool_message((member, call), (target, message, delivery), Answer::Receipt);
    }
    let sent = match team.model_local_message((member, target), (Input::Text(message.into()), delivery, false), stamp) {
        Ok(value) => indented(value)?,
        Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => {
            failure("TOOL_FAILED", message)
        }
        Err(ManagedFault::Wire(WireFault::Run(Fault::Finished))) => {
            failure("TOOL_FAILED", "Agent team is closed".into())
        }
        Err(error) => return Err(error),
    };
    Ok(LocalResult::complete(sent))
}

pub(super) fn close_input(input: &serde_json::Value, surface: Surface) -> Result<(&str, CloseMode), String> {
    let fields = input.as_object().ok_or("close_agent arguments must be an object")?;
    let (target, noun, mode) = match surface {
        Surface::Lean => {
            if fields.keys().any(|field| field != "target") {
                return Err("unknown close_agent field".into());
            }
            ("target", "A2A member name", CloseMode::Lean)
        }
        Surface::Legacy => {
            if fields
                .keys()
                .any(|field| !matches!(field.as_str(), "name" | "cancelRunning"))
            {
                return Err("close_agent arguments contain unknown fields".into());
            }
            let cancel = fields
                .get("cancelRunning")
                .map(|value| value.as_bool().ok_or("close_agent cancelRunning must be a boolean"))
                .transpose()?
                .unwrap_or(false);
            ("name", "managed agent name", CloseMode::Legacy { cancel })
        }
    };
    let target = super::required_text(fields.get(target), noun)?;
    Ok((target, mode))
}
