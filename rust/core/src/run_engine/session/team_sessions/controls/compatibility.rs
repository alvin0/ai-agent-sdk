//! Legacy control arguments and return shapes backed by the owned coordinator.
use super::super::coordinator::closing::CloseMode;
use super::{
    Delivery, Input, JsonSession, ManagedFault, MemberId, Stamp, TeamRun, Tool, ToolOutcome, failure, invalid,
    read_arguments, rendered,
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
    if !raw.as_object().is_some_and(serde_json::Map::is_empty) {
        return Ok(invalid("list_agents takes no arguments"));
    }
    rendered(team.model_roster(member, session)?)
}

pub(super) fn message(
    team: &mut TeamRun,
    member: MemberId,
    (tool, arguments): (Tool, &str),
    stamp: &Stamp,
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
    let Some(fields) = raw.as_object().filter(|fields| {
        fields
            .keys()
            .all(|field| matches!(field.as_str(), "target" | "message"))
    }) else {
        return Ok(invalid("A2A tool arguments contain unknown fields"));
    };
    let target = match super::required_text(fields.get("target"), "A2A member name") {
        Ok(target) => target,
        Err(message) => return Ok(invalid(&message)),
    };
    if let Err(error) = crate::team::validate_member_name(target, "A2A member name") {
        return Ok(invalid(&error.message));
    }
    let message = match super::required_text(fields.get("message"), "message") {
        Ok(message) => message,
        Err(message) => return Ok(invalid(&message)),
    };
    if team.managed.as_ref().is_some_and(|owner| owner.collaborating()) {
        return team.peer_message((member, target), message, stamp);
    }
    let delivery = if tool == Tool::Followup {
        Delivery::Wakeup
    } else {
        Delivery::Quiet
    };
    match team.model_local_message((member, target), (Input::Text(message.into()), delivery, false), stamp) {
        Ok(value) => rendered(value),
        Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => {
            Ok(failure("TOOL_FAILED", message))
        }
        Err(ManagedFault::Wire(WireFault::Run(crate::run_engine::Fault::Finished))) => {
            Ok(failure("TOOL_FAILED", "Agent team is closed".into()))
        }
        Err(error) => Err(error),
    }
}

pub(super) fn close_input(input: &serde_json::Value, surface: Surface) -> Result<(&str, CloseMode), String> {
    let fields = input.as_object().ok_or("close_agent arguments must be an object")?;
    let (target, mode) = match surface {
        Surface::Lean => {
            if fields.keys().any(|field| field != "target") {
                return Err("unknown close_agent field".into());
            }
            ("target", CloseMode::Lean)
        }
        Surface::Legacy => {
            if fields
                .keys()
                .any(|field| !matches!(field.as_str(), "name" | "cancelRunning"))
            {
                return Err("unknown close_agent field".into());
            }
            let cancel = fields
                .get("cancelRunning")
                .map(|value| value.as_bool().ok_or("cancelRunning must be a boolean"))
                .transpose()?
                .unwrap_or(false);
            ("name", CloseMode::Legacy { cancel })
        }
    };
    let target = super::required_text(fields.get(target), "A2A member name")?;
    Ok((target, mode))
}
