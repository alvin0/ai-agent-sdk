//! Resolve concurrent lifecycle callback receipts in registration order.
pub(super) mod admission;
mod callback;
use callback::CallbackReceipt;
pub(super) mod compact;
pub(super) mod dispatch;
pub(super) mod notice;
mod output;
pub(super) mod prompts;
pub(super) mod results;
pub(super) mod session;
pub(super) mod stop;
pub(super) mod tools;
mod value;
pub(super) mod work;
use output::Output;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub(super) struct HookId(u32);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(super) enum Event {
    SessionStart,
    SessionEnd,
    UserPromptSubmit,
    PreToolUse,
    PermissionRequest,
    PermissionDenied,
    PostToolUse,
    PostToolUseFailure,
    PostToolBatch,
    Stop,
    StopFailure,
    PreCompact,
    PostCompact,
    SubagentStart,
    SubagentStop,
    TaskCreated,
    TaskCompleted,
    InstructionsLoaded,
    PreModelSwitch,
    PostModelSwitch,
    Notification,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum OnFailure {
    Ignore,
    Block,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Registration {
    id: HookId,
    event: Event,
    on_failure: OnFailure,
    background: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Decision {
    Allow,
    Ask,
    Deny,
    Abort,
    Block,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(transparent)]
struct HostValue(u32);

#[derive(Debug, Deserialize)]
#[serde(from = "CallbackReceipt")]
enum ResultKind {
    Returned { output: Value },
    Failed { message: String },
    Threw { label: Option<String> },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    id: HookId,
    result: ResultKind,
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
    result: Option<HostValue>,
    system: Vec<String>,
    context: Vec<String>,
    instructions: Vec<String>,
    errors: Vec<(HookId, String)>,
    successes: Vec<HookId>,
}

impl Event {
    const fn match_field(self) -> Option<&'static str> {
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

    pub(super) fn name(self) -> &'static str {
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
            decision: event.failure_decision().map(|decision| (decision, Some(message))),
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

    fn record_failure(&mut self, event: Event, item: &Registration, message: String) {
        if item.on_failure == OnFailure::Block
            && !item.background
            && let Some(decision) = event.failure_decision()
        {
            self.record_decision(decision, Some(message.clone()));
        }
        self.errors.push((item.id, message));
    }

    fn record_output(&mut self, event: Event, item: &Registration, mut output: Output) {
        self.system.extend(output.system_message.take());
        self.context.extend(output.additional_context.take());
        self.successes.push(item.id);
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
        self.args = output.updated_args.map(|value| value.handle).or(self.args);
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
    for Receipt { id, result } in receipts {
        let item = eligible.get(&id).ok_or(Fault::UnknownRegistration)?;
        let normalized = match result {
            ResultKind::Returned { output } => serde_json::from_value::<Output>(output)
                .map_err(|_| "invalid hook output".to_owned())
                .and_then(|output| {
                    output.validate(event, item.background).map_err(str::to_owned)?;
                    Ok(output)
                }),
            ResultKind::Failed { message } => Err(message),
            ResultKind::Threw { label } => Err(format!("hook {} failed", label.as_deref().unwrap_or(event.name()))),
        };
        if outputs.insert(id, normalized).is_some() {
            return Err(Fault::DuplicateReceipt);
        }
    }
    let conflicts = conflicts(&outputs, &eligible);
    let mut result = Resolution::default();
    for item in registry.iter().filter(|item| eligible.contains_key(&item.id)) {
        let output = outputs.remove(&item.id).ok_or(Fault::MissingReceipt)?;
        match (output, conflicts.get(&item.id)) {
            (_, Some(field)) => {
                let message = format!("conflicting hook outputs for {}.{field}", event.name());
                result.record_failure(event, item, message);
            }
            (Ok(output), None) => result.record_output(event, item, output),
            (Err(message), None) => result.record_failure(event, item, message),
        }
    }
    Ok(result)
}

fn conflicts(
    outputs: &BTreeMap<HookId, Result<Output, String>>,
    registry: &BTreeMap<HookId, &Registration>,
) -> BTreeMap<HookId, &'static str> {
    let mut conflicts = BTreeMap::new();
    let synchronous = || {
        outputs.iter().filter_map(|(id, result)| {
            let item = registry.get(id)?;
            (!item.background)
                .then(|| result.as_ref().ok().map(|output| (*id, output)))
                .flatten()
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
mod tests {
    use super::{Decision, Event, Fault, HookId, Receipt, Registration, resolve};

    #[test]
    fn completion_order_does_not_change_fail_closed_conflict_resolution() -> Result<(), serde_json::Error> {
        let registry: Vec<Registration> = serde_json::from_str(
            r#"[
            {"id":7,"event":"UserPromptSubmit","onFailure":"block","background":false},
            {"id":9,"event":"UserPromptSubmit","onFailure":"ignore","background":false}
        ]"#,
        )?;
        let make = |id, prompt| {
            serde_json::from_value(serde_json::json!({
                "id": id, "result": { "kind": "returned", "output": { "updatedPrompt": prompt } },
            }))
        };
        for receipts in [
            vec![make(9, "right")?, make(7, "left")?],
            vec![make(7, "left")?, make(9, "right")?],
        ] {
            let result = resolve(Event::UserPromptSubmit, &registry, &[HookId(7), HookId(9)], receipts);
            assert!(matches!(result, Ok(result)
                if result.errors.len() == 2 && result.prompt.is_none()
                    && matches!(result.decision, Some((Decision::Block, _)))));
        }
        let receipts: Vec<Receipt> = vec![make(7, "same")?, make(7, "same")?];
        assert!(matches!(
            resolve(Event::UserPromptSubmit, &registry, &[HookId(7), HookId(9)], receipts),
            Err(Fault::DuplicateReceipt)
        ));
        Ok(())
    }
}
