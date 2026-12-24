mod compatibility;
mod dependency_result;
mod shared;

use super::{
    JsonSession, ManagedFault, MemberId, TeamRun, batch_tool,
    mailbox::{Delivery, Input},
    wait_input,
};
use crate::{
    run_engine::{
        Fault, ToolOutcome,
        protocol::EffectId,
        protocol::ToolFailure,
        session::Stamp,
        wire::{WireFault, decode},
    },
    team::{managed_catalog::Tool, validate_member_name},
};
use serde_json::{Value, json};

pub(super) enum LocalResult {
    Complete(Box<ToolOutcome>),
    Park(waits::Request),
    Cancel(super::coordinator::closing::Cancel),
    Prepare(super::worker_setup::continuations::Spawn),
}

impl LocalResult {
    pub(super) fn complete(outcome: ToolOutcome) -> Self {
        Self::Complete(Box::new(outcome))
    }
}

use super::waits;

struct SendInput<'a> {
    target: &'a str,
    message: &'a str,
    interrupt: bool,
}

impl<'a> SendInput<'a> {
    fn parse(value: &'a Value, sender: &str) -> Result<Self, String> {
        let fields = value.as_object().ok_or("send_input arguments must be an object")?;
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "target" | "message" | "interrupt"))
        {
            return Err("unknown send_input field".into());
        }
        let target = required_text(fields.get("target"), "A2A member name")?;
        validate_member_name(target, "A2A member name").map_err(|error| error.message)?;
        if target == sender {
            return Err("cannot send_input to yourself".into());
        }
        let message = required_text(fields.get("message"), "message")?;
        let interrupt = fields
            .get("interrupt")
            .map(|value| value.as_bool().ok_or("interrupt must be a boolean"))
            .transpose()?
            .unwrap_or(false);
        Ok(Self {
            target,
            message,
            interrupt,
        })
    }
}

fn required_text<'a>(value: Option<&'a Value>, name: &str) -> Result<&'a str, String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !crate::provider_http::policy::js_trim(text).is_empty())
        .ok_or_else(|| format!("{name} must be a non-empty string"))
}

pub(super) fn read_arguments(raw: &str) -> Result<Value, ToolFailure> {
    let raw = crate::provider_http::policy::js_trim(raw);
    if raw.is_empty() {
        return Ok(json!({}));
    }
    decode(raw).map_err(|error| match error {
        WireFault::Input(error) => ToolFailure {
            code: "MALFORMED_ARGUMENTS".into(),
            message: format!(
                "arguments were not valid JSON: {}",
                crate::js_json::syntax::message(raw, &error)
            ),
        },
        error => ToolFailure {
            code: "INVALID_ARGUMENTS".into(),
            message: format!("invalid arguments: {error}"),
        },
    })
}

pub(super) fn perform(
    team: &mut TeamRun,
    (member, session): (MemberId, &JsonSession),
    (id, tool, arguments, public): (EffectId, Tool, &str, bool),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let outcome = match tool {
        Tool::BoardPost
        | Tool::BoardAppend
        | Tool::BoardSubscribe
        | Tool::BoardChannels
        | Tool::BoardList
        | Tool::BoardRead => match team.forum_tool(member, (tool, arguments), (&stamp.at, false)) {
            Ok(value) => rendered(value),
            Err(message) => Ok(invalid(message)),
        },
        Tool::MemoryRead | Tool::MemoryNote => shared::memory(team, member, (tool, arguments), &stamp.at),
        Tool::Send => {
            let input = match read_arguments(arguments) {
                Ok(input) => input,
                Err(error) => {
                    return Ok(LocalResult::complete(ToolOutcome {
                        error: Some(error),
                        ..ToolOutcome::default()
                    }));
                }
            };
            let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
            match SendInput::parse(&input, managed.member_name(member)?) {
                Ok(input) => send(team, member, input, stamp),
                Err(message) => Ok(invalid(&message)),
            }
        }
        Tool::TaskCreate | Tool::TaskUpdate | Tool::TaskList => team.board_tool(member, (tool, arguments), stamp),
        Tool::List => compatibility::roster(team, (member, session), arguments),
        Tool::Message | Tool::Followup => compatibility::message(team, member, (tool, arguments), stamp),
        Tool::Spawn => return spawn(team, session, (id, arguments), stamp),
        Tool::Close => return close(team, (member, id), arguments, stamp),
        Tool::Wait => {
            let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
            let compatibility = public
                || matches!(
                    managed.model_tool_surface,
                    crate::team::managed_catalog::Surface::Legacy
                );
            return prepare_wait(team, (member, id), (arguments, compatibility), stamp);
        }
        Tool::Result => retained_result(team, member, (arguments, public)),
        Tool::DependencyResult => dependency_result::read(team, member, arguments),
        Tool::SpawnBatch => return batch_tool::perform(team, (member, session), (id, arguments), stamp),
        Tool::Progress => match read_arguments(arguments) {
            Ok(input) => team
                .managed
                .as_mut()
                .ok_or(WireFault::Run(Fault::InvalidConfig))?
                .configure_progress(&input, stamp),
            Err(error) => Ok(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            }),
        },
    }?;
    Ok(LocalResult::complete(outcome))
}

fn retained_result(
    team: &mut TeamRun,
    member: MemberId,
    (arguments, public): (&str, bool),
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
    let arguments = match crate::team::result_page::parse_value(&raw) {
        Ok(arguments) => arguments,
        Err(error) => return Ok(invalid(&error.message)),
    };
    match team.retained_result_page(member, (&arguments, public)) {
        Ok(value) => rendered(value),
        Err(ManagedFault::Argument { message, .. }) => Ok(failure("TOOL_FAILED", message)),
        Err(error) => Err(error),
    }
}

fn prepare_wait(
    team: &TeamRun,
    (member, id): (MemberId, EffectId),
    (arguments, compatibility): (&str, bool),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let raw = match read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => {
            return Ok(LocalResult::complete(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            }));
        }
    };
    let input = match wait_input::Input::parse(&raw) {
        Ok(input) => input,
        Err(error) => return Ok(LocalResult::complete(invalid(error.message()))),
    };
    if compatibility && !input.explicit_targets {
        return Ok(LocalResult::complete(invalid(wait_input::Invalid::Targets.message())));
    }
    let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let targets = match managed.wait_targets(member, input.targets.as_deref()) {
        Ok(targets) => targets,
        Err(message) => return Ok(LocalResult::complete(failure("TOOL_FAILED", message))),
    };
    if targets.is_empty() {
        return if input.explicit_targets {
            Ok(LocalResult::complete(invalid(wait_input::Invalid::Targets.message())))
        } else {
            Ok(LocalResult::complete(rendered(
                json!({"results":[],"timed_out":false}),
            )?))
        };
    }
    let budget = match managed.wait_budget(&input) {
        Ok(budget) => budget,
        Err(error @ wait_input::Invalid::TimeoutRange) => {
            return Ok(LocalResult::complete(failure("TOOL_FAILED", error.message().into())));
        }
        Err(error) => return Ok(LocalResult::complete(invalid(error.message()))),
    };
    let compatibility = compatibility
        .then(|| managed.wait_compatibility(&targets, (stamp, budget)))
        .transpose()?;
    let receipts = if compatibility.is_some() {
        None
    } else {
        Some(team.model_wait_receipts(&targets)?)
    };
    let request = waits::Request {
        receipts,
        effect: id,
        targets,
        expires_at: budget.map(|ms| stamp.monotonic_ms + ms),
        batch: None,
        compatibility,
    };
    Ok(LocalResult::Park(request))
}

fn spawn(
    team: &mut TeamRun,
    session: &JsonSession,
    (effect, arguments): (EffectId, &str),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let value = match read_arguments(arguments) {
        Ok(value) => value,
        Err(error) => {
            return Ok(LocalResult::complete(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            }));
        }
    };
    let attempt = super::batch_refusals::single(team, &value);
    let request = match super::super::managed_request::SpawnRequest::model(value) {
        Ok(request) => request,
        Err(error) => return Ok(LocalResult::complete(invalid(&error))),
    };
    match team.spawn_from_model(session, request, stamp) {
        Ok((outcome, worker)) => team.single_spawn_setup(effect, worker, rendered(outcome)?),
        Err(error) => {
            if let Some(attempt) = attempt {
                team.reject_batch(vec![attempt], super::batch_refusals::reason(&error), stamp);
            }
            match error {
                ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. } => {
                    Ok(LocalResult::complete(failure("TOOL_FAILED", message)))
                }
                error => Err(error),
            }
        }
    }
}

fn send(team: &mut TeamRun, member: MemberId, input: SendInput, stamp: &Stamp) -> Result<ToolOutcome, ManagedFault> {
    let SendInput {
        target,
        message,
        interrupt,
    } = input;
    let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let Some(recipient) = managed.address(target) else {
        return Ok(failure("TOOL_FAILED", format!("unknown worker '{target}'")));
    };
    if managed.collaborating() && !interrupt {
        return team.peer_message((member, target), message, stamp);
    }
    let worker_route = recipient != MemberId::LEAD && managed.worker_input_allowed(member);
    if worker_route && interrupt && managed.worker_inputs_protected() {
        return rendered(json!({"target":target,"accepted":false,"error":"The host protects unfinished work."}));
    }
    let accepted = if worker_route {
        team.accept_model_input((member, recipient), (message.into(), interrupt), stamp)
    } else {
        team.model_local_message(
            (member, target),
            (Input::Text(message.into()), Delivery::Quiet, false),
            stamp,
        )
        .map(|_| ())
    };
    match accepted {
        Ok(_) => rendered(json!({"target":target,"accepted":true})),
        Err(ManagedFault::Argument { message, .. } | ManagedFault::Roster { message, .. }) => {
            Ok(failure("TOOL_FAILED", message))
        }
        Err(ManagedFault::Wire(WireFault::Run(Fault::Finished))) => {
            Ok(failure("TOOL_FAILED", "Agent team is closed".into()))
        }
        Err(error) => Err(error),
    }
}

pub(super) fn close(
    team: &mut TeamRun,
    (member, id): (MemberId, EffectId),
    arguments: &str,
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let input = match read_arguments(arguments) {
        Ok(input) => input,
        Err(error) => {
            return Ok(LocalResult::complete(ToolOutcome {
                error: Some(error),
                ..ToolOutcome::default()
            }));
        }
    };
    let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let (target, mode) = match compatibility::close_input(&input, managed.model_tool_surface) {
        Ok(input) => input,
        Err(error) => return Ok(LocalResult::complete(invalid(&error))),
    };
    if let Err(fault) = validate_member_name(target, "A2A member name") {
        return Ok(LocalResult::complete(invalid(&fault.message)));
    }
    team.close_from_model((member, id), (target, mode), stamp)
}

pub(super) fn invalid(message: &str) -> ToolOutcome {
    failure("INVALID_ARGUMENTS", format!("invalid arguments: {message}"))
}

pub(super) fn failure(code: &str, message: String) -> ToolOutcome {
    ToolOutcome {
        error: Some(ToolFailure {
            code: code.into(),
            message,
        }),
        admitted: !matches!(code, "INVALID_ARGUMENTS" | "MALFORMED_ARGUMENTS"),
        ..ToolOutcome::default()
    }
}

pub(super) fn rendered(value: Value) -> Result<ToolOutcome, ManagedFault> {
    let text = serde_json::to_string(&value)
        .map(crate::js_json_utf16::escape_embedded_json)
        .map_err(WireFault::Output)?;
    Ok(ToolOutcome {
        value: Some(value),
        content: Some(vec![crate::model::ContentBlock {
            kind: "text".into(),
            fields: crate::model::ExtraFields::from_iter([("text".into(), json!(text))]),
        }]),
        admitted: true,
        ..ToolOutcome::default()
    })
}
