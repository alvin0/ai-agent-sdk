//! The child receipt path is independent of the suspended outer tool scheduler.
use super::{Error, Event, Packet, PreparedTool, Session, ToolReview};
pub use crate::run_engine::program::{ChildTicket, ProgramStep};
use crate::{
    code_mode::{ChildCall, CodeModeError, ProgramStart, ProgramTool},
    run_engine::{
        Completion, Effect, ToolMode, deep::clarification, program::Attachment, session_stream::ProgramTrace,
    },
};

/// The next command and any events to publish before it.
pub struct ChildPacket {
    /// Events in the parent run's stream. Empty when not streaming.
    pub events: Vec<Event>,
    /// The sole outstanding child effect or its final answer.
    pub step: ProgramStep,
}

/// Exclusive access to one live program, on either a plain or a resident session.
pub struct ProgramSession<'a>(pub(in crate::run_engine::session) &'a mut super::JsonSession);

impl Session {
    /// Borrow the suspended tool scheduler for child calls.
    pub fn program_session(&mut self) -> ProgramSession<'_> {
        ProgramSession(&mut self.state)
    }

    /// Take the grant for a newly started program, if present.
    pub fn program_start(&self, packet: &mut Packet) -> Option<Result<ProgramStart, CodeModeError>> {
        grant(&self.state, packet)
    }

    /// Admit a child against its live parent's grants and budget.
    pub fn call_child(&mut self, call: ChildCall, at: &str) -> Result<ChildPacket, Error> {
        self.program_session().call_child(call, at)
    }

    /// Continue a child from the host's answer.
    pub fn resume_child(
        &mut self,
        ticket: ChildTicket,
        receipt: Completion,
        at: (&str, u64),
    ) -> Result<ChildPacket, Error> {
        self.program_session().resume_child(ticket, receipt, at)
    }

    /// Retire a child after its parent returns.
    pub fn end_child(
        &mut self,
        ticket: ChildTicket,
        receipt: Option<Completion>,
        at: (&str, u64),
    ) -> Result<ChildPacket, Error> {
        self.program_session().end_child(ticket, receipt, at)
    }
}

fn grant(state: &super::JsonSession, packet: &mut Packet) -> Option<Result<ProgramStart, CodeModeError>> {
    let port = state.active.as_ref()?.run.programs.as_ref()?;
    let grant = packet.effects.iter_mut().find_map(|effect| match effect {
        Effect::StartTool { action, .. } => action.program.take(),
        _ => None,
    })?;
    Some(match grant {
        Attachment::Open { id, descriptors } => port
            .programs
            .reader(id)
            .map(|results| ProgramStart {
                owner: id,
                results,
                catalog: descriptors.into_iter().map(ProgramTool::from).collect(),
            })
            .map_err(|_| CodeModeError::internal()),
        Attachment::Rejected { code, message } => Err(CodeModeError::new(code, message)),
    })
}

impl ProgramSession<'_> {
    /// Take the grant for a program in this packet, if present.
    pub fn program_start(&self, packet: &mut Packet) -> Option<Result<ProgramStart, CodeModeError>> {
        grant(self.0, packet)
    }

    /// Admit one child against its live parent's grants, call allowance and tool budget.
    pub fn call_child(&mut self, call: ChildCall, at: &str) -> Result<ChildPacket, Error> {
        let active = self.0.active.as_mut().ok_or_else(|| Error::host("no active session"))?;
        let port = active
            .run
            .programs
            .as_mut()
            .ok_or_else(|| Error::host("no active program"))?;
        let raw = serde_json::value::to_raw_value(&call.args).map_err(|e| Error::host(e.to_string()))?;
        let before = port.active_trace(call.owner).is_some();
        let step = port.programs.native_start(call.owner, call.name, (&raw, call.retain))?;
        let mut events = Vec::new();
        if !before
            && let Some(trace) = port.active_trace(call.owner)
            && let Some(stream) = &active.stream
        {
            events.extend(stream.nested_event(ProgramTrace::Open(trace, Some(raw.get())), at)?);
        }
        Ok(ChildPacket { step, events })
    }

    /// Return the single effect receipt with UTC time and epoch milliseconds.
    pub fn resume_child(
        &mut self,
        ticket: ChildTicket,
        receipt: Completion,
        at: (&str, u64),
    ) -> Result<ChildPacket, Error> {
        self.continue_child(ticket, (Some(receipt), false), at)
    }

    /// The executor returned. Cut off pending permissions or report the final settlement of a body.
    pub fn end_child(
        &mut self,
        ticket: ChildTicket,
        receipt: Option<Completion>,
        at: (&str, u64),
    ) -> Result<ChildPacket, Error> {
        self.continue_child(ticket, (receipt, true), at)
    }

    fn continue_child(
        &mut self,
        ticket: ChildTicket,
        receipt: (Option<Completion>, bool),
        at: (&str, u64),
    ) -> Result<ChildPacket, Error> {
        let active = self.0.active.as_mut().ok_or_else(|| Error::host("no active session"))?;
        let port = active
            .run
            .programs
            .as_mut()
            .ok_or_else(|| Error::host("no active program"))?;
        let id = ticket.owner;
        let before = port.active_trace(id).map(|(_, name, _)| name.to_owned());
        let step = port.programs.native_resume(ticket, receipt, at.1)?;
        let trace = active.child_changes(id, before)?;
        let mut events = Vec::new();
        if let Some(stream) = &active.stream {
            for event in trace.events() {
                events.extend(stream.nested_event(event, at.0)?);
            }
        }
        Ok(ChildPacket { step, events })
    }
}

impl ToolReview {
    /// Set the outer call and prepare any engine-owned control. Application tools use the normal host.
    pub fn child(&mut self, parent: &str) -> Result<Option<PreparedTool>, Error> {
        self.context.parent_call_id = Some(parent.to_owned());
        if self.tool_name != clarification::ASK {
            return Ok(None);
        }
        let context = &self.context;
        clarification::Request::from_args(context.call_id.clone(), (context.turn, context.step), &self.args).map_err(
            |message| Error::Tool {
                code: "INVALID_ARGUMENTS".into(),
                message,
            },
        )?;
        let args = self.args.clone();
        Ok(Some(PreparedTool::new(ToolMode::Exclusive, async move { Ok(args) })))
    }
}

use crate::run_engine::{AgentRun, Fault, Step, ToolCall};

/// One host-issued program call. Its child budget is the same as for a standalone wire host.
pub(in crate::run_engine::session) struct Direct {
    turn: u32,
    step: u32,
    maximum: f64,
    call: ToolCall,
}

impl Direct {
    pub(in crate::run_engine::session) fn schedule(self, run: &mut AgentRun) -> Result<Step, Fault> {
        let runtime = run.programs.as_mut().ok_or(Fault::InvalidConfig)?;
        runtime.standalone = true;
        run.config.turn = self.turn;
        run.steps = self.step;
        run.config.max_tool_calls = Some(self.maximum);
        run.budget = crate::run_engine::step_budget::State::new(run.config.max_tool_calls);
        let mut step = Step::default();
        run.schedule_tools(&mut step, vec![self.call])?;
        run.publish_with_notices(step)
    }
}

impl Session {
    /// Schedule one registered program and its children, without asking a model for a turn.
    /// The supplied prompt is ignored. Use a new session for each standalone invocation.
    pub fn start_program(
        &mut self,
        input: super::RunInput,
        name: &str,
        invocation: crate::code_mode::ProgramInvocation,
    ) -> Result<Packet, Error> {
        self.check_open()?;
        let programs = self.programs.as_deref();
        let maximum = programs
            .and_then(|config| config.admission_limit(name))
            .ok_or_else(|| Error::config(format!("Unknown program tool {name}")))?;
        let mut command = super::Start::typed(input, None, self.request_settings);
        command.input = None;
        command.programs = programs.cloned();
        command.direct_program = Some(Box::new(Direct {
            turn: invocation.turn,
            step: invocation.step,
            maximum,
            call: ToolCall {
                call_id: invocation.call_id,
                tool_name: name.to_owned(),
                raw_arguments: serde_json::json!({"code":invocation.code}).to_string(),
            },
        }));
        let queue = Some(super::RunEvents::typed());
        let packet = self.state.start_admitted(command, queue, super::publication::owned)?;
        Ok(self.attach_history(packet))
    }
}
