//! Suspend a publication only when the installed observer needs to run.
mod callback;
mod compaction;
mod details;
mod ending;
mod memory_store;
mod program_child;
mod queue;
mod wait;
use super::{
    Action, CaptureReply, Fault, Name, Observation, Phase, SpanHandle, SpanReply,
    hooks::{Hook, Operation},
    record::Ended,
};
use crate::run_engine::{Event, Step, lifecycle_hooks::handled::Heard, report::Status, session::Stamp};
use details::{fields, resolves_context, tool_data};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    ops::ControlFlow,
};

pub(in crate::run_engine) type Data = Map<String, Value>;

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
    admitted: Option<Stamp>,
    skills_observed: bool,
    turn: Option<SpanHandle>,
    turn_admitted: bool,
    /// The question to a person that the run waits for.
    wait: Option<SpanHandle>,
    program_wait: Option<SpanHandle>,
    memory_store: Option<SpanHandle>,
    compaction: Option<SpanHandle>,
    maintenance_hook: Option<(Hook, SpanHandle)>,
    tools: BTreeMap<String, SpanHandle>,
    tool_finish: Vec<ToolEnd>,
    hook: Option<(Operation, Option<SpanHandle>)>,
    /// How that hook ends, once the hooks inside it are over.
    ending: Option<Ended>,
    /// A hook of the SDK itself that nobody calls.
    around: Option<SpanHandle>,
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
    OpenTurn {
        number: u32,
        model: String,
    },
    OpenPreparation {
        name: Name,
        action: &'static str,
        ended: Ended,
    },
    EndPreparation(SpanHandle, Ended),
    OpenWait {
        call_id: String,
        data: Data,
    },
    CloseWait(Ended),
    OpenMemoryStore(&'static str),
    CloseMemoryStore {
        status: Status,
        data: Data,
    },
    OpenTools(Vec<(String, String)>),
    EndTools(Vec<ToolEnd>),
    OpenHook(Operation),
    Maintenance(compaction::TransitionKind),
    CloseHook(SpanHandle, Ended),
    Records(callback::Told),
    EnterHook(Hook),
    LeaveHook(Ended),
    AbandonTools,
    EndTurn {
        status: Status,
        data: Data,
    },
    EndRun {
        status: Status,
        data: Data,
    },
}

struct PendingCapture {
    span: SpanHandle,
    data: Data,
}

/// The mode of the run and its limit of rounds.
pub(in crate::run_engine) type Plan = (crate::run_engine::deep::Mode, Option<u64>);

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
        (mode, max_turns): Plan,
    ) -> Result<Vec<Action>, Fault> {
        if self.root.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let data = fields(json!({
            "agentId": agent,
            "mode": mode.name(),
            "maxTurns": max_turns.map_or_else(|| json!("auto"), |limit| json!(limit)),
        }));
        let context = fields(json!({ "conversationId": conversation, "sessionId": conversation }));
        let (span, action) = observation.open(Name::Run, (None, context), stamp)?;
        self.root = Some(span);
        self.admitted = Some(stamp.clone());
        self.awaiting.push(PendingCapture { span, data });
        Ok(vec![action])
    }

    pub(in crate::run_engine) fn admit_turn(&mut self, turn: u32, model: &str, capture_memory: bool) {
        if self.turn_admitted {
            return;
        }
        self.turn_admitted = true;
        self.prepare(capture_memory);
        self.next.push_back(Transition::OpenTurn {
            number: turn,
            model: model.into(),
        });
    }

    pub(in crate::run_engine) fn admission(&mut self, mut notes: Vec<super::record::Note>, prompts: usize) {
        let submit = notes.split_off(notes.len().saturating_sub(prompts));
        self.enqueue_notes(notes);
        if !submit.is_empty() {
            self.enqueue_skills(Status::Success.into());
            self.skills_observed = true;
            self.enqueue_notes(submit);
        }
    }

    pub(in crate::run_engine) fn prepare(&mut self, capture_memory: bool) {
        if !self.skills_observed {
            self.enqueue_skills(Status::Success.into());
        }
        if capture_memory {
            self.next.push_back(Transition::OpenPreparation {
                name: Name::Memory,
                action: "capture-objective",
                ended: Status::Success.into(),
            });
        }
    }

    pub(in crate::run_engine) fn enqueue_skills(&mut self, ended: Ended) {
        self.next.push_back(Transition::OpenPreparation {
            name: Name::Skill,
            action: "discover-and-restore",
            ended,
        });
    }

    pub(in crate::run_engine) fn observe_tool_batch_hook(&mut self, enabled: bool) {
        self.after_tool_batch = enabled;
    }

    /// The memory of this step stays unread.
    pub(in crate::run_engine) const fn skip_render(&mut self, turn_step: u32) {
        self.rendered_step = turn_step;
    }

    pub(in crate::run_engine) fn enqueue_step(&mut self, step: &Step, render: Option<u32>, mut heard: Heard) {
        self.hold_completed_tools(&step.events);
        let stored = heard.stored.take();
        let maintained = heard.maintained.take();
        let heard = self.enqueue_inner_hooks(heard);
        // A question can end together with its announcement.
        let open = self.wait.is_some();
        if open {
            self.enqueue_wait_end(step);
        }
        self.enqueue_tool_events(&step.events);
        self.enqueue_wait(step);
        if !open {
            self.enqueue_wait_end(step);
        }
        if stored.is_none() {
            self.queue_memory_store(step);
        }
        self.enqueue_notes(heard);
        if let Some(turn) = stored {
            self.end_turn(turn);
            self.queue_memory_store(step);
            return;
        }
        let ControlFlow::Continue(implicit) = self.enqueue_maintenance_hook(step, (render, maintained)) else {
            return;
        };
        // The memory comes after every context section, also after those of the programs.
        let render = render.filter(|&turn_step| turn_step > self.rendered_step && !resolves_context(step));
        if let Some(turn_step) = render {
            self.rendered_step = turn_step;
        }
        if implicit {
            self.enqueue_implicit_step(render.is_some());
        }
        let hook = step.effects.iter().find_map(Operation::from_effect);
        let before_step = hook
            .as_ref()
            .is_some_and(|operation| operation.kind == Hook::BeforeStep);
        if render.is_some() && !implicit && !before_step {
            self.enqueue_memory_render();
        }
        if let Some(operation) = hook {
            self.enqueue_hook(operation);
        }
        if before_step && render.is_some() {
            self.enqueue_memory_render();
        }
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
        while actions.is_empty()
            && let Some(transition) = self.next.pop_front()
        {
            self.apply(transition, observation, (stamp, &mut actions))?;
        }
        Ok(actions)
    }

    fn capture_opened(&mut self, observation: &mut Observation, stamp: &Stamp) -> Result<Vec<Action>, Fault> {
        let mut events = Vec::with_capacity(self.awaiting.len());
        for PendingCapture { span, data } in std::mem::take(&mut self.awaiting) {
            let admission = self.admitted.take();
            let start = admission.as_ref().unwrap_or(stamp);
            events.push((observation.event(span, (Phase::Start, start), data)?, false));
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
            Transition::OpenPreparation { name, action, ended } => {
                let (span, open) = observer.open(name, (Some(root), Map::new()), stamp)?;
                self.awaiting.push(PendingCapture {
                    span,
                    data: fields(json!({ "action": action })),
                });
                self.next.push_front(Transition::EndPreparation(span, ended));
                actions.push(open);
            }
            Transition::EndPreparation(span, ended) | Transition::CloseHook(span, ended) => {
                observer.close_batch(vec![(span, ended.status, ended.data(), false)], stamp, actions)?;
            }
            Transition::OpenMemoryStore(action) => {
                self.open_memory_store(observer, (root, action), (stamp, actions))?
            }
            Transition::CloseMemoryStore { status, data } => {
                self.close_memory_store(observer, (status, data), (stamp, actions))?;
            }
            Transition::OpenWait { call_id, data } => {
                self.open_wait(observer, (root, call_id, data), (stamp, actions))?;
            }
            Transition::CloseWait(ended) => self.close_wait(observer, ended, (stamp, actions))?,
            Transition::OpenTools(tools) => self.open_tools(observer, (root, tools), (stamp, actions))?,
            Transition::EndTools(tools) => self.end_tools(observer, tools, (stamp, actions))?,
            Transition::Maintenance(transition) => {
                self.apply_maintenance(transition, (observer, root), (stamp, actions))?
            }
            Transition::OpenHook(operation) => self.start_hook(operation, (observer, root), (stamp, actions))?,
            Transition::Records(told) => self.tell_records(told, (observer, root), (stamp, actions))?,
            Transition::EnterHook(hook) => {
                let (span, action) = self.open_hook(observer, (root, &hook), stamp)?;
                self.around = Some(span);
                actions.push(action);
            }
            Transition::LeaveHook(ended) => {
                let span = self.around.take().ok_or(Fault::InvalidSpanHandle)?;
                observer.close_batch(vec![(span, ended.status, ended.data(), false)], stamp, actions)?;
            }
            Transition::AbandonTools => self.abandon_tools(observer, (stamp, actions))?,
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
