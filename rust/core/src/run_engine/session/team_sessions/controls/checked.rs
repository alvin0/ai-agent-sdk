//! The argument object seen by policies and the owned request for execution
//! come from one parse. A replacement is a new request, never a patched one.
use super::super::{
    batch_input::{Dispatch, SpawnBatch},
    batch_refusals,
    coordinator::closing::CloseMode,
    wait_input,
};
use super::{
    Caller, EffectId, JsonSession, LocalResult, ManagedFault, MemberId, SendInput, Stamp, TeamRun, Tool, batch_tool,
    compatibility, indented, input, validate_member_name,
};
use crate::{run_engine::session::managed_request::SpawnRequest, team::managed_catalog::Surface};
use serde_json::{Value, json};

type Parsed = Result<(Value, Request), String>;

pub(in crate::run_engine::session::team_sessions) enum Request {
    Spawn(SpawnRequest),
    Batch(SpawnBatch),
    Send(String, String, bool),
    Message(String, String),
    Close(String, CloseMode),
    Wait(Vec<String>, Option<Value>, bool),
    Result,
    List,
    Other,
}

pub(in crate::run_engine::session::team_sessions) struct Checked {
    pub(in crate::run_engine::session::team_sessions) view: Value,
    request: Request,
}

impl Checked {
    pub(in crate::run_engine::session::team_sessions) fn parse(
        team: &TeamRun,
        member: MemberId,
        tool: Tool,
        raw: Value,
    ) -> Result<Self, String> {
        let owner = team.managed.as_ref().ok_or("Agent team is closed")?;
        let (view, request) = match tool {
            Tool::Spawn => {
                let request = SpawnRequest::model(raw.clone())?;
                (raw, Request::Spawn(request))
            }
            Tool::SpawnBatch => batch(raw)?,
            Tool::Send => {
                let name = owner.member_name(member).map_err(|e| e.to_string())?;
                send(&raw, name, owner.worker_input_allowed(member))?
            }
            Tool::Message | Tool::Followup => {
                let (target, message) = compatibility::message_input(&raw)?;
                let command = Request::Message(target.into(), message.into());
                (raw, command)
            }
            Tool::Wait => wait(owner, member, &raw)?,
            Tool::Close => close(&raw, owner.model_tool_surface)?,
            Tool::Result => {
                let page = crate::team::result_page::parse_value(&raw).map_err(|e| e.message)?;
                (page, Request::Result)
            }
            Tool::List => {
                compatibility::check_roster(&raw)?;
                (raw, Request::List)
            }
            _ => (raw, Request::Other),
        };
        Ok(Self { view, request })
    }

    pub(in crate::run_engine::session::team_sessions) fn execute(
        self,
        team: &mut TeamRun,
        (member, id, tool, session): (MemberId, EffectId, Tool, &JsonSession),
        stamp: &Stamp,
    ) -> Result<LocalResult, ManagedFault> {
        let caller = Caller::Public(member, id);
        match self.request {
            Request::Spawn(request) => {
                let attempt = batch_refusals::single(team, &self.view);
                super::admit_spawn(team, session, (id, request, attempt), stamp)
            }
            Request::Batch(batch) => {
                let attempts = batch_refusals::attempted(team, &self.view);
                batch_tool::admit(team, (member, session), (id, batch, attempts), stamp)
            }
            Request::Send(target, message, interrupt) => {
                let input = SendInput {
                    target: &target,
                    message: &message,
                    interrupt,
                };
                input::send(team, (member, caller), input, stamp)
            }
            Request::Message(target, message) => {
                compatibility::deliver(team, (member, caller), (tool, &target, &message), stamp)
            }
            Request::Close(target, mode) => team.close_from_model((member, id), (&target, mode), stamp),
            Request::Wait(names, timeout, legacy) => {
                let targets = names.iter().map(String::as_str).collect();
                let input = wait_input::Input {
                    targets: Some(targets),
                    explicit_targets: false,
                    timeout: timeout.as_ref(),
                };
                super::begin_wait(team, (member, id), (input, legacy), stamp)
            }
            Request::Result => super::read_result(team, member, (&self.view, false)).map(LocalResult::complete),
            Request::List => indented(team.model_roster(member, session)?).map(LocalResult::complete),
            Request::Other => {
                let arguments = self.view.to_string();
                super::perform(team, (caller, session), (tool, &arguments, false), stamp)
            }
        }
    }
}

fn wait(owner: &super::super::coordinator::Coordinator, member: MemberId, raw: &Value) -> Parsed {
    let legacy = matches!(owner.model_tool_surface, Surface::Legacy);
    let input = wait_input::Input::parse(raw, legacy).map_err(|e| e.message().to_owned())?;
    let targets = match input.targets {
        Some(names) => names.into_iter().map(str::to_owned).collect(),
        None if legacy => return Err(wait_input::Invalid::Targets.message().into()),
        None => owner
            .wait_targets(member, (None, false))?
            .into_iter()
            .map(|id| owner.member_name(id).map(str::to_owned).map_err(|e| e.to_string()))
            .collect::<Result<Vec<_>, _>>()?,
    };
    let mut view = json!({"targets": targets});
    if let Some(timeout) = input.timeout {
        if !timeout.is_number() {
            return Err(wait_input::Invalid::TimeoutType.message().into());
        }
        if let Value::Object(fields) = &mut view {
            fields.insert("timeoutMs".into(), timeout.clone());
        }
    }
    Ok((view, Request::Wait(targets, input.timeout.cloned(), legacy)))
}

fn send(raw: &Value, name: &str, redirects: bool) -> Parsed {
    let SendInput {
        target,
        message,
        interrupt,
    } = SendInput::parse(raw, name, redirects)?;
    let view = json!({ "target": target, "message": message, "interrupt": interrupt });
    Ok((view, Request::Send(target.into(), message.into(), interrupt)))
}

fn close(raw: &Value, surface: Surface) -> Parsed {
    let (target, mode) = compatibility::close_input(raw, surface)?;
    validate_member_name(target, "A2A member name").map_err(|e| e.message)?;
    let view = match mode {
        CloseMode::Legacy { cancel } => json!({"name": target, "cancelRunning": cancel}),
        CloseMode::Lean => json!({"target": target}),
    };
    Ok((view, Request::Close(target.into(), mode)))
}

fn batch(raw: Value) -> Parsed {
    let request = SpawnBatch::parse(raw.clone(), u16::MAX).map_err(|e| e.message())?;
    let mut tasks = raw.get("tasks").cloned().unwrap_or_default();
    let ids = tasks
        .as_array_mut()
        .into_iter()
        .flatten()
        .map(|task| task.as_object_mut().and_then(|v| v.remove("item_id")))
        .collect::<Vec<_>>();
    let view = json!({"tasks": tasks, "ids": ids, "join": request.dispatch == Dispatch::Join});
    Ok((view, Request::Batch(request)))
}
