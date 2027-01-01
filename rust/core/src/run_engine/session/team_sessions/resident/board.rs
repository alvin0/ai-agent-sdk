//! Task reservations and lifecycle dispatch use the same coordinator as wire board commands.
use super::super::{
    controls,
    coordinator::collaboration::{self, Decision},
};
use super::{
    Batch, CollaborationBoardSnapshot, CollaborationTaskView, CreateCollaborationTask, Error, Member, Moment,
    TaskFilter, Team, UpdateCollaborationTask,
};
use crate::run_engine::{
    Completion, EffectId,
    agent::{HookBatch, Receipts},
    session::Stamp,
};
use crate::team::managed_catalog::Tool;
use serde_json::{Value, json};

/// A create or update submitted for a single member. No revision changes until all hooks have answered.
pub struct BoardEdit {
    create: bool,
    input: Value,
}
impl From<CreateCollaborationTask> for BoardEdit {
    fn from(input: CreateCollaborationTask) -> Self {
        Self {
            create: true,
            input: json!(input),
        }
    }
}
impl From<UpdateCollaborationTask> for BoardEdit {
    fn from(input: UpdateCollaborationTask) -> Self {
        Self {
            create: false,
            input: json!(input),
        }
    }
}

/// A control waiting for the board's write reservation.
pub struct TaskControl {
    id: EffectId,
    tool: Tool,
    raw: String,
    stamp: Stamp,
}
/// Return a published board mutation, refusal or lifecycle stop to the right model turn.
pub struct TaskContinuation(EffectId);
impl TaskControl {
    pub(in crate::run_engine::session::team_sessions) fn new(
        id: EffectId,
        tool: Tool,
        raw: String,
        stamp: Stamp,
    ) -> Self {
        Self { id, tool, raw, stamp }
    }
    /// Prepare the model arguments, preserving the id of the suspended tool.
    pub fn split(self) -> (TaskContinuation, Result<BoardEdit, Error>, Moment) {
        let create = self.tool == Tool::TaskCreate;
        let edit = collaboration::arguments(self.tool, &self.raw)
            .map(|input| BoardEdit { create, input })
            .map_err(|failure| Error::Tool {
                code: failure.code,
                message: failure.message,
            });
        (TaskContinuation(self.id), edit, collect_time(self.stamp))
    }
}

fn collect_time(stamp: Stamp) -> Moment {
    Moment {
        at: stamp.at,
        elapsed_ms: stamp.monotonic_ms,
    }
}

impl TaskContinuation {
    /// Return the result to the original model tool, keeping task tools outside its work budget.
    pub fn finish(self, result: Result<CollaborationTaskView, Error>, at: Moment) -> Result<Receipts, Error> {
        let outcome = match result {
            Ok(value) => controls::indented(json!(value))?,
            Err(Error::Tool { code, message }) => controls::failure(&code, message),
            Err(error) => return Err(error),
        };
        let result = controls::for_model(Box::new(outcome));
        Ok(Receipts {
            at,
            model: None,
            estimate: None,
            replies: vec![Completion::Tool { id: self.0, result }],
        })
    }
}
/// A board mutation either requests the member's lifecycle handlers or publishes one revision.
pub enum TaskDecision {
    /// Await the selected task hook handlers, without a team lock.
    Consult(Box<HookBatch>),
    /// Published view and any members woken by the mutation.
    Published(CollaborationTaskView, Box<Batch>),
}

fn refusal(error: Value) -> Error {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("TOOL_FAILED")
        .to_owned();
    if code == "LIFECYCLE_HOOK_STOP" {
        Error::Hook { code, message }
    } else {
        Error::Tool { code, message }
    }
}

impl Team {
    /// Resolve the current generation of a local task author. No default member is implied.
    pub fn collaboration_member(&self, actor: &str) -> Result<Member, Error> {
        use crate::team::coordination::control::Owner;
        let member = self.member(actor);
        let owner = Owner::resolve(member == Some(Member::lead()), || Ok::<_, Error>(member))?;
        owner
            .collaboration(Member::lead, || actor.to_owned())
            .map_err(Error::host)
    }

    fn board(&self) -> Result<&crate::team::Board, Error> {
        self.state
            .0
            .managed
            .as_ref()
            .and_then(|owner| owner.collaboration.as_ref())
            .map(|c| &c.board)
            .ok_or_else(|| Error::host("task board unavailable"))
    }
    /// Snapshot of committed tasks. A pending mutation is never visible.
    pub fn task_snapshot(&self) -> Result<CollaborationBoardSnapshot, Error> {
        Ok(self.board()?.snapshot())
    }
    /// Read committed tasks with the requested filters, computing readiness at this revision.
    pub fn tasks(&self, filter: &TaskFilter) -> Result<Vec<CollaborationTaskView>, Error> {
        Ok(self.board()?.tasks(filter))
    }
    /// Request a revision change. Only one write reservation can be active.
    pub fn edit_task(&mut self, member: Member, edit: BoardEdit, now: Moment) -> Result<TaskDecision, Error> {
        self.check(member)?;
        self.board()?;
        let decision = self
            .state
            .0
            .request_change(member.0, (edit.create, &edit.input), &now.into())?;
        self.task_decision(decision)
    }
    /// Resume with the current member's lifecycle answers.
    pub fn resolve_task(&mut self, answer: Completion) -> Result<TaskDecision, Error> {
        let Completion::LifecycleAdmission { reply, .. } = answer else {
            return Err(Error::host("invalid task receipt"));
        };
        let decision = self.state.0.settle_change(Some(reply))?;
        self.task_decision(decision)
    }
    /// Release the reservation when a callback or its caller is cancelled.
    pub fn discard_task(&mut self) -> Result<(), Error> {
        self.state.0.settle_change(None)?.map(drop).map_err(refusal)
    }
    fn task_decision(&mut self, decision: Result<Decision, Value>) -> Result<TaskDecision, Error> {
        match decision.map_err(refusal)? {
            Decision::Applied(task) => Ok(TaskDecision::Published(
                task,
                Box::new(self.finish(Default::default(), vec![])?),
            )),
            Decision::Consult { wave, input, .. } => Ok(TaskDecision::Consult(Box::new(HookBatch::wave(
                EffectId(0),
                wave,
                *input,
            )?))),
            Decision::Discarded => Err(Error::host("discarded task")),
        }
    }
}
