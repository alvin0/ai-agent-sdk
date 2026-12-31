//! A reply can start a worker and use it at once. The other call begins when that worker is set up.
use super::super::{ManagedFault, MemberId, TeamRun};
use super::controls::read_arguments;
use crate::{run_engine::EffectId, team::managed_catalog::Tool};
use serde_json::Value;

/// A call that has not begun.
pub(in crate::run_engine::session::team_sessions) struct HeldCall {
    caller: MemberId,
    /// The worker that the call starts.
    starts: Option<String>,
    behind: Vec<MemberId>,
    pub(super) tool: Tool,
    pub(super) arguments: String,
    pub(super) public: Option<bool>,
    pub(super) checked: Option<Box<super::controls::Checked>>,
}

impl TeamRun {
    /// Hold a call about workers that other calls of the same reply are setting up.
    pub(super) fn hold_call(
        &mut self,
        (caller, effect): (MemberId, EffectId),
        (tool, arguments, public): (Tool, &str, Option<bool>),
        checked: &mut Option<Box<super::controls::Checked>>,
    ) -> Option<Vec<MemberId>> {
        let reads = matches!(tool, Tool::Wait | Tool::Spawn | Tool::List | Tool::Result);
        if !reads || self.preparing.commissioned(caller).next().is_none() {
            return None;
        }
        let raw;
        let input = match checked {
            Some(request) => &request.view,
            None => {
                raw = read_arguments(arguments).ok()?;
                &raw
            }
        };
        let names = names(tool, input);
        let mut starting = self.starting(caller, names.as_deref()).ok()?;
        starting.extend(self.behind_held(caller, names.as_deref()));
        if starting.is_empty() {
            return None;
        }
        starting.sort_unstable();
        starting.dedup();
        let name = input.get("name").and_then(Value::as_str);
        let arguments = arguments.to_owned();
        let call = HeldCall {
            caller,
            starts: name.filter(|_| tool == Tool::Spawn).map(str::to_owned),
            behind: starting.clone(),
            tool,
            arguments,
            public,
            checked: checked.take(),
        };
        self.held_calls.insert(effect, call);
        Some(starting)
    }

    /// What the held calls wait for that start one of these workers.
    fn behind_held(&self, caller: MemberId, names: Option<&[&str]>) -> impl Iterator<Item = MemberId> {
        self.held_calls
            .values()
            .filter(move |held| held.caller == caller)
            .filter(move |held| {
                let starts = held.starts.as_deref();
                starts.is_some_and(|name| names.is_none_or(|names| names.contains(&name)))
            })
            .flat_map(|held| held.behind.iter().copied())
    }

    fn starting(&self, caller: MemberId, names: Option<&[&str]>) -> Result<Vec<MemberId>, ManagedFault> {
        let mut starting = Vec::new();
        for worker in self.preparing.commissioned(caller) {
            let owner = self.managed.as_ref();
            let name = owner.map(|owner| owner.member_name(worker)).transpose()?;
            if names.is_none_or(|names| names.iter().any(|&named| Some(named) == name)) {
                starting.push(worker);
            }
        }
        Ok(starting)
    }
}

/// The workers that the arguments name. The roster and a wait without names are about all of them.
fn names(tool: Tool, arguments: &Value) -> Option<Vec<&str>> {
    let listed = |field| arguments.get(field).and_then(Value::as_array);
    let list = match tool {
        Tool::List => return None,
        Tool::Result => return arguments.get("target").and_then(Value::as_str).map(|name| vec![name]),
        Tool::Wait => listed("targets")?,
        _ => match listed("dependsOn").or_else(|| listed("depends_on")) {
            Some(list) => list,
            None => return Some(Vec::new()),
        },
    };
    Some(list.iter().filter_map(Value::as_str).collect())
}
