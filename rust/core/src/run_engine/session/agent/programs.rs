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

impl Session {
    /// Take the grant for a newly started program, if the packet includes one.
    pub fn program_start(&self, packet: &mut Packet) -> Option<Result<ProgramStart, CodeModeError>> {
        let port = self.state.active.as_ref()?.run.programs.as_ref()?;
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

    /// Admit one child against its live parent's grants, call allowance and tool budget.
    pub fn call_child(&mut self, call: ChildCall, at: &str) -> Result<ChildPacket, Error> {
        let active = self
            .state
            .active
            .as_mut()
            .ok_or_else(|| Error::host("no active session"))?;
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
        let active = self
            .state
            .active
            .as_mut()
            .ok_or_else(|| Error::host("no active session"))?;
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
