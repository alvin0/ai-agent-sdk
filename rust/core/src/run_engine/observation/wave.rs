//! Suspend a publication only when the installed observer needs to run.
mod approval;
mod compaction;
mod details;
mod memory_store;
mod program_child;
use super::{
    Action, CaptureReply, Fault, Name, Observation, Phase, SpanHandle, SpanReply,
    hooks::{Hook, Operation},
};
use crate::run_engine::{Completion, Event, Outcome, Step, report::Status, session::Stamp};
use details::{fields, reason_name, tool_data, tool_status};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};

type Data = Map<String, Value>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine) struct Replies {
    pub(super) spans: Vec<SpanReply>,
    pub(super) captures: Vec<CaptureReply>,
}

#[derive(Default)]
pub(in crate::run_engine) struct Wave {
    opening: RootPhase,
    root: Option<SpanHandle>,
    turn: Option<SpanHandle>,
    turn_admitted: bool,
    approval: Option<SpanHandle>,
    program_approval: Option<SpanHandle>,
    memory_store: Option<SpanHandle>,
    compaction: Option<SpanHandle>,
    maintenance_hook: Option<SpanHandle>,
    tools: BTreeMap<String, SpanHandle>,
    tool_finish: Vec<ToolEnd>,
    hook: Option<(Operation, Option<SpanHandle>)>,
    after_tool_batch: bool,
    rendered_step: u32,
    awaiting: Vec<PendingCapture>,
    next: VecDeque<Transition>,
}

#[derive(Default)]
enum RootPhase {
    #[default]
    Span,
    Capture,
    Ready,
}

type ToolEnd = (String, Status, Data);

enum Transition {
    OpenTurn { number: u32, model: String },
    OpenPreparation { name: Name, action: &'static str },
    EndPreparation(SpanHandle),
    OpenApproval { call_id: String, tool_name: String },
    CloseApproval(Status),
    OpenMemoryStore(&'static str),
    CloseMemoryStore { status: Status, data: Data },
    OpenTools(Vec<(String, String)>),
    EndTools(Vec<ToolEnd>),
    OpenHook(Operation),
    Maintenance(compaction::TransitionKind),
    CloseHook(SpanHandle, Status),
    RecordHook(Hook, Status),
    EndTurn { status: Status, data: Data },
    EndRun { status: Status, data: Data },
}

struct PendingCapture {
    span: SpanHandle,
    data: Data,
}

impl Wave {
    pub(in crate::run_engine) fn opening(&self) -> bool {
        !matches!(self.opening, RootPhase::Ready)
    }

    pub(in crate::run_engine) fn root(&self) -> Option<SpanHandle> {
        self.root
    }

    pub(in crate::run_engine) fn open(
        &mut self,
        (observation, stamp): (&mut Observation, &Stamp),
        (agent, conversation): (&str, &str),
        max_turns: Option<u64>,
    ) -> Result<Vec<Action>, Fault> {
        if self.root.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let data = fields(json!({
            "agentId": agent,
            "mode": "basic",
            "maxTurns": max_turns.map_or_else(|| json!("auto"), |limit| json!(limit)),
        }));
        let context = fields(json!({ "conversationId": conversation, "sessionId": conversation }));
        let (span, action) = observation.open(Name::Run, (None, context), stamp)?;
        self.root = Some(span);
        self.awaiting.push(PendingCapture { span, data });
        Ok(vec![action])
    }

    pub(in crate::run_engine) fn admit_turn(&mut self, turn: u32, model: &str, capture_memory: bool) {
        if self.turn_admitted {
            return;
        }
        self.turn_admitted = true;
        self.next.push_back(Transition::OpenPreparation {
            name: Name::Skill,
            action: "discover-and-restore",
        });
        if capture_memory {
            self.next.push_back(Transition::OpenPreparation {
                name: Name::Memory,
                action: "capture-objective",
            });
        }
        self.next.push_back(Transition::OpenTurn {
            number: turn,
            model: model.into(),
        });
    }

    pub(in crate::run_engine) fn observe_tool_batch_hook(&mut self, enabled: bool) {
        self.after_tool_batch = enabled;
    }

    pub(in crate::run_engine) fn enqueue_step(&mut self, step: &Step, render: Option<u32>) {
        self.enqueue_approval(step);
        self.enqueue_tool_events(&step.events);
        self.queue_memory_store(step);
        if self.enqueue_maintenance_hook(step, render) {
            return;
        }
        let render = render.filter(|&turn_step| turn_step > self.rendered_step);
        if let Some(turn_step) = render {
            self.rendered_step = turn_step;
        }
        if step.implicit_before_step {
            self.next
                .push_back(Transition::RecordHook(Hook::BeforeStep, Status::Success));
        }
        let hook = step.effects.iter().find_map(Operation::from_effect);
        if render.is_some() && hook.is_none_or(|operation| operation.kind != Hook::BeforeStep) {
            self.enqueue_memory_render();
        }
        if let Some(operation) = hook {
            if operation.kind.opens_after_callback() {
                self.hook = Some((operation, None));
            } else {
                self.next.push_back(Transition::OpenHook(operation));
            }
            if operation.kind == Hook::BeforeStep && render.is_some() {
                self.enqueue_memory_render();
            }
        }
    }

    fn enqueue_memory_render(&mut self) {
        self.next.push_back(Transition::OpenPreparation {
            name: Name::Memory,
            action: "render",
        });
    }

    pub(in crate::run_engine) fn settled_hook(&self, replies: &[Completion]) -> Option<Status> {
        let (operation, _) = self.hook?;
        replies.iter().find_map(|reply| operation.settled(reply))
    }

    pub(in crate::run_engine) fn finish_hook(&mut self, status: Status) {
        let Some((operation, span)) = self.hook.take() else {
            return;
        };
        if operation.kind.holds_completed_tools() {
            self.enqueue_completed_tools();
        }
        self.next
            .push_back(span.map_or(Transition::RecordHook(operation.kind, status), |span| {
                Transition::CloseHook(span, status)
            }));
    }

    fn enqueue_completed_tools(&mut self) {
        if !self.tool_finish.is_empty() {
            self.next
                .push_back(Transition::EndTools(std::mem::take(&mut self.tool_finish)));
        }
    }

    fn enqueue_tool_events(&mut self, events: &[Event]) {
        let mut started = Vec::new();
        let mut finished = Vec::new();
        for event in events {
            match event {
                Event::ToolCall { call } => started.push((call.call_id.clone(), call.tool_name.clone())),
                Event::ToolResult { call, result, .. } => {
                    let status = tool_status(result);
                    finished.push((call.call_id.clone(), status, tool_data(result.error.as_ref())));
                }
                _ => {}
            }
        }
        // The run publishes a tool phase in registration order. A wave never sorts
        // operations by callback settlement time.
        if !started.is_empty() {
            self.next.push_back(Transition::OpenTools(started));
        }
        self.tool_finish.extend(finished);
        if !self.after_tool_batch {
            self.enqueue_completed_tools();
        }
    }

    pub(in crate::run_engine) fn finish(&mut self, outcome: &Outcome, status: Status, data: Data) {
        if self.hook.is_some_and(|(_, span)| span.is_some()) {
            self.finish_hook(status);
        }
        self.enqueue_completed_tools();
        self.close_unsettled_maintenance(status);
        if self.turn_admitted {
            self.next.push_back(Transition::EndTurn {
                status,
                data: fields(json!({
                    "reason": reason_name(outcome), "steps": outcome.steps, "toolCalls": outcome.tool_calls,
                })),
            });
        }
        self.next.push_back(Transition::EndRun { status, data });
    }

    pub(in crate::run_engine) fn receive(
        &mut self,
        observation: &mut Observation,
        replies: Replies,
        stamp: &Stamp,
    ) -> Result<(Vec<Action>, Vec<SpanHandle>), Fault> {
        let forgotten = observation.receive_wave(replies.spans, replies.captures)?;
        self.opening = match self.opening {
            RootPhase::Span => RootPhase::Capture,
            RootPhase::Capture | RootPhase::Ready => RootPhase::Ready,
        };
        Ok((self.advance(observation, stamp)?, forgotten))
    }

    pub(in crate::run_engine) fn advance(
        &mut self,
        observation: &mut Observation,
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let mut actions = self.capture_opened(observation, stamp)?;
        if actions.is_empty()
            && let Some(transition) = self.next.pop_front()
        {
            self.apply(transition, observation, (stamp, &mut actions))?;
        }
        Ok(actions)
    }

    fn capture_opened(&mut self, observation: &mut Observation, stamp: &Stamp) -> Result<Vec<Action>, Fault> {
        let mut events = Vec::with_capacity(self.awaiting.len());
        for PendingCapture { span, data } in std::mem::take(&mut self.awaiting) {
            events.push((observation.event(span, (Phase::Start, stamp), data)?, false));
        }
        if events.is_empty() {
            Ok(Vec::new())
        } else {
            observation.capture(events)
        }
    }

    fn apply(
        &mut self,
        transition: Transition,
        observer: &mut Observation,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let root = self.root.ok_or(Fault::InvalidSpanHandle)?;
        match transition {
            Transition::OpenTurn { number, model } => {
                let (span, action) = observer.open(Name::Turn, (Some(root), Map::new()), stamp)?;
                self.turn = Some(span);
                self.awaiting.push(PendingCapture {
                    span,
                    data: fields(json!({ "turn": number, "model": model })),
                });
                actions.push(action);
            }
            Transition::OpenPreparation { name, action } => {
                let (span, open) = observer.open(name, (Some(root), Map::new()), stamp)?;
                self.awaiting.push(PendingCapture {
                    span,
                    data: fields(json!({ "action": action })),
                });
                self.next.push_front(Transition::EndPreparation(span));
                actions.push(open);
            }
            Transition::EndPreparation(span) => {
                observer.close_batch(vec![(span, Status::Success, Map::new(), false)], stamp, actions)?;
            }
            Transition::OpenMemoryStore(action) => {
                self.open_memory_store(observer, (root, action), (stamp, actions))?
            }
            Transition::CloseMemoryStore { status, data } => {
                self.close_memory_store(observer, (status, data), (stamp, actions))?;
            }
            Transition::OpenApproval { call_id, tool_name } => {
                self.open_approval(observer, (root, call_id, tool_name), (stamp, actions))?;
            }
            Transition::CloseApproval(status) => self.close_approval(observer, status, (stamp, actions))?,
            Transition::OpenTools(tools) => self.open_tools(observer, (root, tools), (stamp, actions))?,
            Transition::EndTools(tools) => self.end_tools(observer, tools, (stamp, actions))?,
            Transition::Maintenance(transition) => {
                self.apply_maintenance(transition, (observer, root), (stamp, actions))?
            }
            Transition::OpenHook(operation) => {
                let (span, action) = self.open_hook(observer, (root, operation.kind), stamp)?;
                self.hook = Some((operation, Some(span)));
                actions.push(action);
            }
            Transition::RecordHook(kind, status) => {
                let (span, action) = self.open_hook(observer, (root, kind), stamp)?;
                self.next.push_front(Transition::CloseHook(span, status));
                actions.push(action);
            }
            Transition::CloseHook(span, status) => {
                observer.close_batch(vec![(span, status, Map::new(), false)], stamp, actions)?;
            }
            Transition::EndTurn { status, data } => {
                let turn = self.turn.take().ok_or(Fault::InvalidSpanHandle)?;
                observer.close_batch(vec![(turn, status, data, false)], stamp, actions)?;
            }
            Transition::EndRun { status, data } => {
                observer.close_batch(vec![(root, status, data, true)], stamp, actions)?;
            }
        }
        Ok(())
    }

    fn open_hook(
        &mut self,
        observer: &mut Observation,
        (root, hook): (SpanHandle, Hook),
        stamp: &Stamp,
    ) -> Result<(SpanHandle, Action), Fault> {
        let (span, action) = observer.open(Name::Hook, (Some(root), Map::new()), stamp)?;
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "name": hook.name() })),
        });
        Ok((span, action))
    }

    fn open_tools(
        &mut self,
        observer: &mut Observation,
        (root, tools): (SpanHandle, Vec<(String, String)>),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        for (id, name) in tools {
            let context = fields(json!({ "toolCallId": id }));
            let (span, action) = observer.open(Name::Tool, (Some(root), context), stamp)?;
            self.awaiting.push(PendingCapture {
                span,
                data: fields(json!({ "name": format!("execute_tool {name}") })),
            });
            self.tools.insert(id, span);
            actions.push(action);
        }
        Ok(())
    }

    fn end_tools(
        &mut self,
        observer: &mut Observation,
        tools: Vec<ToolEnd>,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let closed = tools
            .into_iter()
            .filter_map(|(id, status, data)| self.tools.remove(&id).map(|span| (span, status, data, false)))
            .collect();
        observer.close_batch(closed, stamp, actions)
    }
}
