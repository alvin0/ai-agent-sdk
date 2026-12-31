mod checked;
pub(super) use checked::Checked;
pub(super) mod compatibility;
mod validation;
pub(in crate::run_engine) use validation::validate_control;
mod dependency_result;
mod input;
mod shared;

use super::{
    JsonSession, ManagedFault, MemberId, TeamRun, batch_tool,
    mailbox::{Delivery, Input},
    wait_input,
    worker_setup::barriers::Caller,
};
use crate::{
    run_engine::{Fault, ToolOutcome, protocol::EffectId, protocol::ToolFailure, session::Stamp, wire::WireFault},
    team::{managed_catalog::Tool, validate_member_name},
};
use serde_json::{Value, json};

pub(super) enum LocalResult {
    Complete(Box<ToolOutcome>),
    Park(waits::Request),
    Cancel(super::coordinator::closing::Cancel),
    /// The host sends the message of the tool.
    Sending,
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
    /// Only a member that gives work to others can interrupt them.
    fn parse(value: &'a Value, sender: &str, redirects: bool) -> Result<Self, String> {
        let fields = value.as_object().ok_or("send_input arguments must be an object")?;
        if fields
            .keys()
            .any(|key| !(matches!(key.as_str(), "target" | "message") || redirects && key == "interrupt"))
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

pub(super) use crate::run_engine::arguments::read as read_arguments;

/// The answer to a tool call whose arguments are not JSON.
fn unread(error: ToolFailure) -> ToolOutcome {
    ToolOutcome {
        error: Some(error),
        ..ToolOutcome::default()
    }
}

pub(super) fn perform(
    team: &mut TeamRun,
    (caller, session): (Caller, &JsonSession),
    (tool, arguments, public): (Tool, &str, bool),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let (Caller::Managed(member, id) | Caller::Public(member, id)) = caller;
    let outcome = match tool {
        Tool::BoardPost
        | Tool::BoardAppend
        | Tool::BoardSubscribe
        | Tool::BoardChannels
        | Tool::BoardList
        | Tool::BoardRead => match crate::team::forum::BoardQuery::tool(tool, arguments)
            .and_then(|q| team.forum_tool(member, q, (&stamp.at, false)))
        {
            Ok(value) => rendered(value.render()),
            Err(message) => Ok(invalid(message)),
        },
        Tool::MemoryRead | Tool::MemoryNote => shared::memory(team, member, (tool, arguments), &stamp.at),
        Tool::Send => {
            let input = match read_arguments(arguments) {
                Ok(input) => input,
                Err(error) => return Ok(LocalResult::complete(unread(error))),
            };
            let managed = team.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
            let redirects = managed.worker_input_allowed(member);
            match SendInput::parse(&input, managed.member_name(member)?, redirects) {
                Ok(input) => return input::send(team, (member, caller), input, stamp),
                Err(message) => Ok(invalid(&message)),
            }
        }
        Tool::TaskCreate | Tool::TaskUpdate | Tool::TaskList => team.board_tool(member, (tool, arguments), stamp),
        Tool::List => compatibility::roster(team, (member, session), arguments),
        Tool::Message | Tool::Followup => {
            let host = !public && matches!(caller, Caller::Public(..));
            return compatibility::message(team, (member, caller), (tool, arguments, host), stamp);
        }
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
        Tool::SpawnBatch => {
            return batch_tool::perform(team, (member, session), (id, arguments), stamp);
        }
        Tool::Progress => match read_arguments(arguments) {
            Ok(input) => team
                .managed
                .as_mut()
                .ok_or(WireFault::Run(Fault::InvalidConfig))?
                .configure_progress(&input, stamp),
            Err(error) => Ok(unread(error)),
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
    read_result(team, member, (&arguments, public))
}

fn read_result(team: &mut TeamRun, member: MemberId, arguments: (&Value, bool)) -> Result<ToolOutcome, ManagedFault> {
    match team.retained_result_page(member, arguments) {
        Ok(value) => indented(value),
        Err(ManagedFault::Argument {
            code: "TEAM_RESULT_TYPE",
            message,
        }) => Ok(failure("TEAM_RESULT_TYPE", message)),
        Err(ManagedFault::Argument { message, .. }) => Ok(failure("TOOL_FAILED", message)),
        Err(error) => Err(error),
    }
}

fn prepare_wait(
    team: &mut TeamRun,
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
    let input = match wait_input::Input::parse(&raw, compatibility) {
        Ok(input) => input,
        Err(error) => return Ok(LocalResult::complete(invalid(error.message()))),
    };
    if compatibility && input.targets.is_none() {
        return Ok(LocalResult::complete(invalid(wait_input::Invalid::Targets.message())));
    }
    begin_wait(team, (member, id), (input, compatibility), stamp)
}

fn begin_wait(
    team: &mut TeamRun,
    (member, id): (MemberId, EffectId),
    (input, compatibility): (wait_input::Input<'_>, bool),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let managed = team.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
    let targets = match managed.wait_targets(member, (input.targets.as_deref(), compatibility)) {
        Ok(targets) => targets,
        Err(message) => return Ok(LocalResult::complete(failure("TOOL_FAILED", message))),
    };
    if targets.is_empty() && !compatibility {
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
        .then(|| managed.wait_compatibility(input.targets.as_deref().unwrap_or_default(), (stamp, budget)));
    let receipts = if compatibility.as_ref().is_some_and(|c| c.peers.is_empty()) {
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
    admit_spawn(team, session, (effect, request, attempt), stamp)
}

fn admit_spawn(
    team: &mut TeamRun,
    session: &JsonSession,
    (effect, request, attempt): (
        EffectId,
        super::super::managed_request::SpawnRequest,
        Option<super::batch_refusals::Attempt>,
    ),
    stamp: &Stamp,
) -> Result<LocalResult, ManagedFault> {
    let legacy = team
        .managed
        .as_ref()
        .is_some_and(|owner| matches!(owner.model_tool_surface, crate::team::managed_catalog::Surface::Legacy));
    match team.spawn_from_model(session, request, stamp) {
        Ok((outcome, worker)) => {
            let outcome = if legacy { indented(outcome) } else { rendered(outcome) };
            team.single_spawn_setup(effect, worker, outcome?)
        }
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
            extra: Default::default(),
            code: code.into(),
            message,
        }),
        admitted: !matches!(code, "INVALID_ARGUMENTS" | "MALFORMED_ARGUMENTS"),
        ..ToolOutcome::default()
    }
}

/// A model reads one code for every refusal of a team tool. The host gets the exact one.
pub(super) fn for_model(mut outcome: Box<ToolOutcome>) -> Box<ToolOutcome> {
    if let Some(failure) = outcome
        .error
        .as_mut()
        .filter(|failure| failure.code.starts_with("TEAM_"))
    {
        failure.code = "TOOL_FAILED".into();
    }
    outcome
}

/// A result of the lean tools, which have a compact text.
pub(super) fn rendered(value: Value) -> Result<ToolOutcome, ManagedFault> {
    let text = serde_json::to_string(&value);
    outcome(value, text)
}

/// A result of a tool without a text of its own, which the model reads like the value of any other tool.
pub(super) fn indented(value: Value) -> Result<ToolOutcome, ManagedFault> {
    let text = serde_json::to_string_pretty(&value);
    outcome(value, text)
}

fn outcome(value: Value, text: serde_json::Result<String>) -> Result<ToolOutcome, ManagedFault> {
    let text = text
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
