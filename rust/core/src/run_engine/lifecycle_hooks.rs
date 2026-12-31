//! Resolve concurrent lifecycle callback receipts in registration order.
mod aborted;
pub(super) mod admission;
mod callback;
mod calls;
pub(super) mod data;
mod event;
pub use event::Event;
mod answer;
mod input;
use callback::CallbackReceipt;
pub(super) mod compact;
pub(super) mod dispatch;
pub(super) mod handled;
pub(super) mod notice;
mod output;
pub(super) mod prompts;
pub(super) mod results;
pub(super) mod session;
pub(super) mod skills;
pub(super) mod stop;
pub(super) mod tools;
pub(super) mod typed;
mod value;
pub(super) mod work;
use super::{observation::record::Record, report::Status, session::Stamp};
use handled::Handler;
use output::Output;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct HookId(u32);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
/// Failure policy for an invalid result, callback error or elapsed deadline.
pub enum OnFailure {
    /// Continue without this output. This is the default.
    Ignore,
    /// Block the operation on events which support that decision.
    Block,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Registration {
    id: HookId,
    event: Event,
    on_failure: OnFailure,
    background: bool,
    /// The id that the application gave to the hook.
    #[serde(default)]
    label: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
/// Requested lifecycle action. An absent decision leaves the event unchanged.
#[non_exhaustive]
pub enum Decision {
    /// Permit this action.
    Allow,
    /// Ask the permission broker before using the tool.
    Ask,
    /// Refuse this action.
    Deny,
    /// Abort the enclosing request.
    Abort,
    /// Block the event or continue at a stop hook.
    Block,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(transparent)]
struct HostValue(u32);

#[derive(Debug)]
enum Returned {
    Captured(Value),
    Typed(Box<Output>),
}

impl Returned {
    fn into_output(self) -> Option<Output> {
        match self {
            Self::Captured(output) => serde_json::from_value(output).ok(),
            Self::Typed(output) => Some(*output),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(from = "CallbackReceipt")]
struct Outcome {
    output: Option<Returned>,
    timed_out: bool,
    aborted: bool,
    window: Option<Box<(Stamp, Stamp)>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    id: HookId,
    result: Outcome,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Fault {
    UnknownRegistration,
    DuplicateReceipt,
    MissingReceipt,
}

#[derive(Debug, Default)]
pub(super) struct Resolution {
    stop: Option<String>,
    decision: Option<(Decision, Option<String>)>,
    prompt: Option<String>,
    args: Option<HostValue>,
    arguments: Option<Value>,
    result: Option<HostValue>,
    system: Vec<String>,
    context: Vec<String>,
    instructions: Vec<String>,
    /// How each hook ended, in the order of their registration.
    handled: Vec<Record>,
}

impl Event {
    /// The input field used for matching. None for unfiltered lifecycle events.
    pub const fn match_field(self) -> Option<&'static str> {
        match self {
            Self::PreToolUse
            | Self::PermissionRequest
            | Self::PermissionDenied
            | Self::PostToolUse
            | Self::PostToolUseFailure => Some("toolName"),
            Self::SessionStart => Some("source"),
            Self::SessionEnd => Some("reason"),
            Self::PreCompact | Self::PostCompact => Some("trigger"),
            Self::SubagentStart | Self::SubagentStop => Some("agentType"),
            Self::StopFailure => Some("error.code"),
            Self::InstructionsLoaded => Some("loadReason"),
            Self::PreModelSwitch | Self::PostModelSwitch => Some("toModel"),
            Self::Notification => Some("notificationType"),
            Self::UserPromptSubmit | Self::PostToolBatch | Self::Stop | Self::TaskCreated | Self::TaskCompleted => None,
        }
    }

    fn permits(self, decision: Decision) -> bool {
        match self {
            Self::PreToolUse => matches!(decision, Decision::Allow | Decision::Ask | Decision::Deny),
            Self::PermissionRequest => matches!(decision, Decision::Allow | Decision::Deny | Decision::Abort),
            Self::PreModelSwitch => matches!(decision, Decision::Allow | Decision::Deny),
            Self::UserPromptSubmit
            | Self::PostToolUse
            | Self::PostToolBatch
            | Self::Stop
            | Self::PreCompact
            | Self::SubagentStart
            | Self::SubagentStop
            | Self::TaskCreated
            | Self::TaskCompleted => decision == Decision::Block,
            _ => false,
        }
    }

    fn failure_decision(self) -> Option<Decision> {
        [Decision::Deny, Decision::Block]
            .into_iter()
            .find(|&decision| self.permits(decision))
    }

    /// Stable name for the wire protocol and settings files.
    pub fn name(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::SessionEnd => "SessionEnd",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::PreToolUse => "PreToolUse",
            Self::PermissionRequest => "PermissionRequest",
            Self::PermissionDenied => "PermissionDenied",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PostToolBatch => "PostToolBatch",
            Self::Stop => "Stop",
            Self::StopFailure => "StopFailure",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::SubagentStart => "SubagentStart",
            Self::SubagentStop => "SubagentStop",
            Self::TaskCreated => "TaskCreated",
            Self::TaskCompleted => "TaskCompleted",
            Self::InstructionsLoaded => "InstructionsLoaded",
            Self::PreModelSwitch => "PreModelSwitch",
            Self::PostModelSwitch => "PostModelSwitch",
            Self::Notification => "Notification",
        }
    }
}

impl Decision {
    const fn precedence(self) -> u8 {
        match self {
            Self::Allow => 0,
            Self::Ask => 1,
            Self::Deny => 2,
            Self::Abort | Self::Block => 3,
        }
    }
}

impl Resolution {
    pub(in crate::run_engine) fn into_system_messages(self) -> Vec<String> {
        self.system
    }

    fn copy_failed(event: Event) -> Self {
        let message = format!("hook input for {} could not be copied", event.name());
        Self {
            decision: event
                .failure_decision()
                .map(|decision| (decision, Some(message.clone()))),
            handled: vec![Handler::unnamed(event).failed(Status::Error, &message)],
            ..Self::default()
        }
    }

    fn record_decision(&mut self, decision: Decision, reason: Option<String>) {
        if self
            .decision
            .as_ref()
            .is_none_or(|(current, _)| current.precedence() < decision.precedence())
        {
            self.decision = Some((decision, reason));
        }
    }

    fn block_on_failure(&mut self, event: Event, item: &Registration, reason: String) {
        if item.on_failure == OnFailure::Block
            && !item.background
            && let Some(decision) = event.failure_decision()
        {
            self.record_decision(decision, Some(reason));
        }
    }

    fn record_output(&mut self, event: Event, item: &Registration, mut output: Output) {
        self.system.extend(output.system_message.take());
        self.context.extend(output.additional_context.take());
        if item.background {
            return;
        }
        if let Some(decision) = output.decision {
            self.record_decision(decision, output.reason);
        }
        if output.proceed == Some(false) && self.stop.is_none() {
            self.stop = output
                .stop_reason
                .or_else(|| Some(format!("{} hook stopped the run", event.name())));
        }
        self.prompt = output.updated_prompt.or(self.prompt.take());
        if let Some(value) = output.updated_args {
            self.args = Some(value.handle);
            self.arguments = output.arguments;
        }
        self.result = output.updated_result.map(|value| value.handle).or(self.result);
        self.instructions.extend(output.custom_instructions);
    }
}

pub(super) fn resolve(
    event: Event,
    registry: &[Registration],
    selected: &[HookId],
    receipts: Vec<Receipt>,
) -> Result<Resolution, Fault> {
    let requested = selected.iter().copied().collect::<BTreeSet<_>>();
    let eligible: BTreeMap<_, _> = registry
        .iter()
        .filter(|row| row.event == event && requested.contains(&row.id))
        .map(|row| (row.id, row))
        .collect();
    if eligible.len() != selected.len() {
        return Err(Fault::UnknownRegistration);
    }
    let mut outputs = BTreeMap::new();
    let mut failures = BTreeMap::new();
    for Receipt { id, mut result } in receipts {
        let item = eligible.get(&id).ok_or(Fault::UnknownRegistration)?;
        let output = result
            .output
            .take()
            .and_then(Returned::into_output)
            .filter(|output| output.validate(event, item.background).is_ok());
        if outputs.insert(id, output).is_some() {
            return Err(Fault::DuplicateReceipt);
        }
        failures.insert(id, result);
    }
    let conflicts = conflicts(&outputs, &eligible);
    let mut result = Resolution::default();
    let hooks = registry.iter().filter(|item| item.event == event).enumerate();
    for (index, item) in hooks.filter(|(_, item)| eligible.contains_key(&item.id)) {
        let output = outputs.remove(&item.id).ok_or(Fault::MissingReceipt)?;
        let ran = failures.remove(&item.id).ok_or(Fault::MissingReceipt)?;
        let handler = Handler::new(item, index, ran.window);
        let record = match (output, conflicts.get(&item.id)) {
            (_, Some(field)) => {
                let message = format!("conflicting hook outputs for {}.{field}", event.name());
                result.block_on_failure(event, item, message.clone());
                handler.failed(Status::Error, &message)
            }
            (Some(output), None) => {
                result.record_output(event, item, output);
                handler.done()
            }
            (None, None) => {
                result.block_on_failure(event, item, format!("hook {} failed", handler.name()));
                match (ran.aborted, ran.timed_out) {
                    (true, _) => handler.cancelled(),
                    (false, true) => handler.failed(Status::Error, "hook timed out"),
                    (false, false) => handler.failed(Status::Error, "hook failed"),
                }
            }
        };
        result.handled.push(record);
    }
    Ok(result)
}

fn conflicts(
    outputs: &BTreeMap<HookId, Option<Output>>,
    registry: &BTreeMap<HookId, &Registration>,
) -> BTreeMap<HookId, &'static str> {
    let mut conflicts = BTreeMap::new();
    let synchronous = || {
        outputs.iter().filter_map(|(id, output)| {
            let item = registry.get(id)?;
            Some((*id, output.as_ref().filter(|_| !item.background)?))
        })
    };
    tag_conflicts(
        synchronous().filter_map(|(id, row)| Some((id, &row.updated_args.as_ref()?.shape))),
        "updatedArgs",
        &mut conflicts,
    );
    tag_conflicts(
        synchronous().filter_map(|(id, row)| Some((id, row.updated_prompt.as_deref()?))),
        "updatedPrompt",
        &mut conflicts,
    );
    tag_conflicts(
        synchronous().filter_map(|(id, row)| Some((id, &row.updated_result.as_ref()?.shape))),
        "updatedResult",
        &mut conflicts,
    );
    conflicts
}

fn tag_conflicts<T: Ord>(
    writers: impl Iterator<Item = (HookId, T)>,
    field: &'static str,
    conflicts: &mut BTreeMap<HookId, &'static str>,
) {
    let (ids, values): (Vec<_>, BTreeSet<_>) = writers.unzip();
    if values.len() > 1 {
        conflicts.extend(ids.into_iter().map(|id| (id, field)));
    }
}

impl Resolution {
    pub(in crate::run_engine) fn task_stop(&self) -> Option<&str> {
        self.stop.as_deref()
    }

    pub(in crate::run_engine) fn task_block(self) -> Option<String> {
        self.stop.or_else(|| match self.decision {
            Some((Decision::Block, reason)) => {
                Some(reason.unwrap_or_else(|| "Task change blocked by lifecycle hook".into()))
            }
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests;
