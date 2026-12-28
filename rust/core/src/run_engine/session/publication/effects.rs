use crate::run_engine::{AgentRun, Effect, EffectId, Event, ModelStage, TerminalHook, session_stream::Surface};
use serde::{Serialize, Serializer};

type Prompt<'a> = (SidebandEffect, &'a [std::sync::Arc<crate::model::Message>]);

/// The consumer hears about the events of a step before the work that it may want to stop.
/// Returns how many of the last events come too late for that: a tool starts with its call,
/// the hook of a failed request with the end of its step, and a request with its step.
pub(super) fn unheard(
    effects: &[Effect],
    events: &[Event],
    active: &super::super::Active,
    notification: Option<&str>,
) -> Option<u32> {
    let run = &active.run;
    if !run.injected.consumer {
        return None;
    }
    if run.told_end().is_some() || run.reporting_end().is_some() {
        return Some(0);
    }
    let announced = matches!(events, [.., Event::ToolCall { .. }]);
    let settled = || events.iter().any(|event| matches!(event, Event::ToolResult { .. }));
    match effects.first()? {
        Effect::Listen { .. } => None,
        // An opening can wait for setup, but never across the checkpoint before dispatch.
        Effect::CheckpointModel { .. } | Effect::CheckpointTool { .. } => Some(0),
        Effect::PrepareTool { .. } if run.classifying_group() => None,
        Effect::PrepareTool { call, .. } if is_program(run, call) => Some(0),
        Effect::AfterToolBatch { .. } if !events.is_empty() => Some(1),
        // The first before callback enters on the opening span, ahead of its reader's next reaction.
        effect if opens_interceptor(effect, notification, announced) => Some(2),
        _ if notification == Some("hold") => Some(0),
        Effect::RequestError { .. } | Effect::Model { .. } | Effect::DispatchModel { .. } => Some(1),
        Effect::ToolPolicy { actions, .. } if ahead(actions, run.config.approval_broker) => None,
        Effect::TerminalHook { .. } if events.is_empty() => Some(0),
        // An input injected at assistant-text can still extend the turn.
        Effect::TerminalHook {
            hook: TerminalHook::BeforeCompletion,
            ..
        } => None,
        Effect::StartTool { .. } if events.is_empty() && body_follows(run) => None,
        Effect::LifecycleAdmission { .. } => match events.last()? {
            Event::HookSystemMessage {
                hook_event_name: "PermissionRequest",
                ..
            } => None,
            Event::HookSystemMessage { .. } => Some(0),
            _ => None,
        },
        Effect::ToolAfter { .. } if settled() => Some(0),
        Effect::PrepareTool { .. }
        | Effect::ToolPolicy { .. }
        | Effect::StartTool { .. }
        | Effect::ExecuteTool { .. } => Some(u32::from(announced)),
        // Producer reads and explicit handoffs drive their own queue. Other callbacks
        // start once the reader has caught up to the event currently in flight.
        Effect::Pull { .. } | Effect::Maintain { .. } => None,
        _ => (!events.is_empty()).then_some(1),
    }
}

fn opens_interceptor(effect: &Effect, notification: Option<&str>, announced: bool) -> bool {
    use crate::run_engine::tool_policy::Effect::Invoke;
    announced
        && notification == Some("hold")
        && matches!(effect, Effect::ToolPolicy { actions, .. } if matches!(actions.first(), Some(Invoke { .. })))
}

// The parent call must precede any events emitted by a nested tool.
fn is_program(run: &AgentRun, call: &crate::run_engine::ToolCall) -> bool {
    run.programs
        .as_ref()
        .is_some_and(|programs| programs.registered(&call.tool_name))
}

fn body_follows(run: &AgentRun) -> bool {
    use crate::run_engine::lifecycle_hooks::Event::PreToolUse;
    !run.config.approval_broker && !run.lifecycle.as_ref().is_some_and(|life| life.registry.has(PreToolUse))
}

fn ahead(actions: &[crate::run_engine::tool_policy::Effect], broker: bool) -> bool {
    use crate::run_engine::tool_policy::Effect::{Broker, ConfirmPermission, Explain, Hook, Invoke, Resolve};
    match actions.first() {
        Some(Hook { wave, .. }) => wave.opens_call() || (broker && wave.permission_hook()),
        Some(Invoke { .. }) => true,
        Some(Resolve { .. } | ConfirmPermission | Explain | Broker { .. }) => broker,
        _ => false,
    }
}

pub(super) fn notification(
    active: &super::super::Active,
    effects: &[Effect],
    events: &[Event],
) -> Option<&'static str> {
    let run = &active.run;
    if !run.injected.consumer {
        return None;
    }
    let surface = active.stream.as_ref()?.surface;
    let inline = surface != Surface::Agent;
    // runAgent starts the first classifier before handing out the last assistant part.
    if surface == Surface::AgentInline && run.classifying_group() && !events.is_empty() {
        return Some("offer");
    }
    if offers(run, events, effects, surface) {
        return Some(match effects.first() {
            _ if inline => "offer",
            Some(Effect::AfterToolBatch { invoke: false, .. }) => "batch",
            _ => "hold",
        });
    }
    if matches!(effects.first(), Some(Effect::ResolveContext { .. }))
        && run.maintenance.is_some()
        && run.history.len() >= 2
    {
        return None;
    }
    if inline && matches!(effects.first(), Some(Effect::LifecycleAdmission { .. })) {
        return Some("announce");
    }
    let broker = run.config.approval_broker;
    // A quick setup can complete before the reader hears the opening event.
    // A suspended callback still yields through the queue's pending notification.
    if !inline && quick_opening(active) && matches!(effects.first(), Some(Effect::BeforeStep { .. })) {
        return None;
    }
    if starts_callback(effects, inline || (!broker && !body_follows(run))) || (broker && permission_hook(effects)) {
        return Some("announce");
    }
    hold_last(run, effects, events).then_some("hold")
}

fn quick_opening(active: &super::super::Active) -> bool {
    // Compaction, observation and prompt review can suspend setup before the request opens.
    let run = &active.run;
    run.steps == 1 && run.maintenance.is_none() && active.observation.is_none() && !run.reviews_prompts()
}

fn starts_callback(effects: &[Effect], announce_call: bool) -> bool {
    use crate::run_engine::tool_policy::Effect::Invoke;
    match effects.first() {
        Some(Effect::BeforeStep { .. } | Effect::ResolveContext { .. } | Effect::Maintain { .. }) => true,
        Some(Effect::TerminalHook { .. }) => true,
        Some(Effect::ToolPolicy { actions, .. }) => announce_call && matches!(actions.first(), Some(Invoke { .. })),
        _ => false,
    }
}

fn offers(
    run: &crate::run_engine::AgentRun,
    events: &[Event],
    effects: &[Effect],
    surface: crate::run_engine::session_stream::Surface,
) -> bool {
    if surface != Surface::Turn
        && !events.is_empty()
        && matches!(
            effects.first(),
            Some(
                Effect::AfterToolBatch { .. }
                    | Effect::TerminalHook {
                        hook: TerminalHook::OnTurnEnd,
                        ..
                    }
            )
        )
    {
        return true;
    }
    if surface == Surface::AgentInline
        && run.config.hooks.needs_before_step()
        && matches!(effects.first(), Some(Effect::Listen { .. }))
        && events.iter().any(|event| matches!(event, Event::ToolResult { .. }))
    {
        return true;
    }
    match events.last() {
        Some(Event::TurnStart { .. }) => {
            surface != Surface::Turn
                && (run.config.hooks.needs_before_step()
                    || run.context.is_some()
                    || (run.maintenance.is_some() && run.history.len() >= 2))
        }
        Some(Event::StepEnd { .. }) => match effects.first() {
            Some(Effect::Listen { .. }) => {
                surface != Surface::Turn && (run.maintenance.is_some() || run.config.hooks.needs_before_step())
            }
            Some(Effect::RequestError { .. } | Effect::BeforeStep { .. }) => surface == Surface::AgentInline,
            Some(Effect::Maintain { .. }) => surface == Surface::Agent && run.config.hooks.needs_before_step(),
            _ => false,
        },
        Some(Event::ToolCall { call, .. }) if is_program(run, call) => false,
        Some(Event::ToolCall { .. }) => match effects.first() {
            Some(Effect::ExecuteTool { .. }) => surface == Surface::Agent,
            // An exclusive body can start with the last result of the preceding parallel group.
            Some(Effect::StartTool { slot, .. }) => {
                surface == Surface::Agent
                    && (run.prepared_ahead(*slot)
                        || events.iter().any(|event| matches!(event, Event::ToolResult { .. })))
            }
            // A preclassified call can open straight into its policy. Keep the same listener boundary.
            Some(Effect::PrepareTool { .. } | Effect::ToolPolicy { .. }) => {
                surface == Surface::Agent || run.config.tool_policy.iter().any(|policy| policy.before)
            }
            _ => false,
        },
        _ => false,
    }
}

fn permission_hook(effects: &[Effect]) -> bool {
    use crate::run_engine::tool_policy::Effect::Hook;
    matches!(effects.first(), Some(Effect::ToolPolicy { actions, .. })
        if matches!(actions.first(), Some(Hook { wave, .. }) if wave.permission_hook()))
}

fn hold_last(run: &crate::run_engine::AgentRun, effects: &[Effect], events: &[Event]) -> bool {
    use crate::run_engine::lifecycle_hooks::Event::{PermissionDenied, PreToolUse};

    let registered = |hook| run.lifecycle.as_ref().is_some_and(|life| life.registry.has(hook));
    match events.last() {
        Some(Event::StepEnd { .. }) => matches!(effects, [Effect::RequestError { .. }]),
        Some(Event::ApprovalRequest { .. }) => run.config.approval_broker && registered(PermissionDenied),
        Some(Event::ToolCall { .. }) => {
            matches!(effects.first(), Some(Effect::PrepareTool { .. }))
                && (run.config.approval_broker || registered(PreToolUse))
        }
        _ => false,
    }
}

pub(super) fn model_messages(effects: &[Effect]) -> Option<Prompt<'_>> {
    let (kind, id, stage, messages) = match effects {
        [Effect::Model { id, messages, stage }] => (ModelEffectKind::Model, id, stage, messages),
        [Effect::CheckpointModel { id, messages, stage }] => (ModelEffectKind::CheckpointModel, id, stage, messages),
        _ => return None,
    };
    Some((
        SidebandEffect {
            kind,
            id: *id,
            stage: *stage,
        },
        messages,
    ))
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum ModelEffectKind {
    Model,
    CheckpointModel,
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct SidebandEffect {
    kind: ModelEffectKind,
    id: EffectId,
    #[serde(skip_serializing_if = "ModelStage::is_standard")]
    stage: ModelStage,
}

impl<'a> super::Publication<'a> {
    pub(in crate::run_engine::session) fn worker_cleanup(effect: &'a Effect) -> Self {
        let mut publication = Self::admission(std::slice::from_ref(effect));
        publication.step.plan = Some(Plan::Cleanup);
        publication
    }
}

pub(super) struct Effects<'a> {
    pub(super) effects: &'a [Effect],
    pub(super) plan: Option<Plan>,
    pub(super) sideband: Option<SidebandEffect>,
}

impl Serialize for Effects<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Packet<T> {
            effects: T,
            #[serde(skip_serializing_if = "Option::is_none")]
            plan: Option<Plan>,
        }

        if let Some(sideband) = self.sideband {
            Packet {
                plan: self.plan,
                effects: [sideband],
            }
            .serialize(serializer)
        } else {
            Packet {
                plan: self.plan,
                effects: self.effects,
            }
            .serialize(serializer)
        }
    }
}

/// These are properties of the issued batch, independent of the identities
/// of the JS functions. In particular the commit receipt survives abort.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Plan {
    Commit,
    Cleanup,
    /// The abort came first, and the callback still hears about it.
    Late,
    Adapter,
    Transport,
    AdapterOrTransport,
}

impl Plan {
    /// The caller aborted the run if `cut` is set, and then the turn ended if `aborted` is set.
    pub(super) fn select(
        effects: &[Effect],
        (aborted, cut): (bool, bool),
        host: Option<&super::super::commands::ModelHost>,
    ) -> Option<Self> {
        match effects {
            [Effect::LifecycleAdmission { request, .. }] if request.survives_abort() => Some(Self::Cleanup),
            [Effect::MemoryStore { .. }] => Some(Self::Commit),
            [Effect::ToolPolicy { actions, .. }] if starts_broker(actions) => Some(Self::Commit),
            [Effect::BeforeStep { .. }] if cut => Some(Self::Cleanup),
            [Effect::TerminalHook { .. }] if aborted || cut => Some(Self::Cleanup),
            [Effect::AfterToolBatch { late: true, .. }] => Some(Self::Late),
            [Effect::ToolAfter { .. } | Effect::RenderToolError { .. } | Effect::SpillToolOutput { .. }] if cut => {
                Some(Self::Late)
            }
            [Effect::Model { .. } | Effect::DispatchModel { .. }] => Self::model(host?),
            _ => None,
        }
    }

    fn model(host: &super::super::commands::ModelHost) -> Option<Self> {
        if host.accounting || host.native || host.report || host.policy || host.projected {
            return None;
        }
        // The adapter gets a direct call as it is. The transport checks it.
        match (host.observer, host.checked) {
            (true, true) => None,
            (true, false) => Some(Self::Adapter),
            (false, true) => Some(Self::Transport),
            (false, false) => Some(Self::AdapterOrTransport),
        }
    }
}

// Starting the broker publishes the request. An abort can cut off the wait for the answer.
fn starts_broker(actions: &[crate::run_engine::tool_policy::Effect]) -> bool {
    matches!(actions, [crate::run_engine::tool_policy::Effect::Broker { .. }])
}

pub(super) fn count_checkpoints(active: &mut super::Active, effects: &[Effect]) {
    if let Some(team) = &mut active.team_reporting
        && effects
            .iter()
            .any(|effect| matches!(effect, Effect::Model { .. } | Effect::DispatchModel { .. }))
        && !active.run.config.hooks.checkpoints_model()
    {
        team.model_checkpoints += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{super::super::commands::ModelHost, Plan};

    #[test]
    fn only_unaccounted_models_may_bypass_the_registry() {
        for mask in 0_u8..128 {
            let host = ModelHost {
                accounting: mask & 1 != 0,
                native: mask & 2 != 0,
                report: mask & 4 != 0,
                policy: mask & 8 != 0,
                observer: mask & 16 != 0,
                projected: mask & 32 != 0,
                checked: mask & 64 != 0,
            };
            let expected = match mask {
                0 => Some(Plan::AdapterOrTransport),
                16 => Some(Plan::Adapter),
                64 => Some(Plan::Transport),
                _ => None,
            };
            assert_eq!(Plan::model(&host), expected);
        }
    }
}
