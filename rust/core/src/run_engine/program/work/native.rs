//! A nested program uses the ordinary tool effects. The outer ticket stays suspended
//! until the executor settles, and the inner ticket is consumed once per receipt.
use super::{Call, ChildId, Completion, Effect, Fault, Parent, Publication, Publish, Reply, Ticket, WireFault, Work};
use crate::{
    code_mode::{CodeModeError, NestedSchema, NestedToolResult, RetainRefused},
    run_engine::{
        self, EffectId,
        program::{child, result, retained},
        protocol::Launch,
    },
};

/// Identity of one child operation. Only the issuing program can continue it.
pub struct ChildTicket {
    drain: bool,
    child: ChildId,
    ticket: Ticket,
    pub(in crate::run_engine) owner: EffectId,
}

impl ChildTicket {
    /// A dispatched body may ignore cancellation. Its work must settle before the parent.
    pub fn drain(&self) -> bool {
        self.drain
    }
}

/// The next operation in the child pipeline.
pub enum ProgramStep {
    /// Execute a regular tool or callback effect, returning its receipt before continuing.
    Perform {
        /// Single-use receipt address.
        ticket: ChildTicket,
        /// The requested work.
        effect: Box<run_engine::Effect>,
        /// True only while the program's wall timer must be suspended.
        waiting: bool,
    },
    /// Return this result to the executor.
    Return(Result<NestedToolResult, CodeModeError>),
}

impl Work {
    pub(in crate::run_engine::program) fn request(
        &mut self,
        name: String,
        args: &serde_json::value::RawValue,
        retain: bool,
    ) -> Result<ProgramStep, WireFault> {
        self.call(Call {
            generation: self.allowed.get(&name).and_then(|tool| tool.definition),
            name,
            arguments: super::Arguments::json(args),
            retain,
            authority_error: None,
            plain_arguments: false,
        })
    }

    pub(in crate::run_engine::program) fn receipt(
        &mut self,
        ticket: ChildTicket,
        (completion, ended): (Option<run_engine::Completion>, bool),
        at: u64,
    ) -> Result<Reply, WireFault> {
        if completion.as_ref().is_some_and(|c| c.id() != EffectId(ticket.ticket.0)) {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        Ok(Reply {
            child: ticket.child,
            ticket: ticket.ticket,
            generation: self.active.as_ref().map(|call| call.definition),
            completion: completion.map(receive).transpose()?,
            at,
            authority_error: None,
            closed: ended.then_some(super::Closed::Ended),
            fault: None,
        })
    }
}

fn receive(receipt: run_engine::Completion) -> Result<Completion, WireFault> {
    use run_engine::Completion::*;
    Ok(match receipt {
        ToolPrepared { preparation, .. } => Completion::Prepared { prepared: preparation },
        ToolPolicy { receipts, .. } => Completion::Authorized { replies: receipts },
        ToolCheckpoint { failure, .. } => Completion::Checkpointed { failure },
        ToolAfter { hook, review, .. } => Completion::Reviewed { hook, review },
        UserInputOpened { .. } => Completion::Asked {},
        UserInputSettled { answer, .. } => Completion::Answered { answer },
        ToolsSettled { mut results, .. } if results.len() == 1 => Completion::Executed {
            outcome: results.pop().ok_or(WireFault::Run(Fault::CompletionKind))?.outcome,
        },
        _ => return Err(WireFault::Run(Fault::CompletionKind)),
    })
}

impl Publish for ProgramStep {
    fn step(step: child::Step<'_>, parent: &Parent) -> Result<Self, WireFault> {
        let ticket = ChildTicket {
            drain: matches!(&step.effect, Some(Effect::Execute { .. } | Effect::Review { .. })),
            child: step.child,
            ticket: step.ticket,
            owner: parent.id,
        };
        let effect = step.effect.ok_or(WireFault::Run(Fault::CompletionKind))?;
        let waiting = matches!(
            effect,
            Effect::Execute { waits: true, .. }
                | Effect::Answer { waits: true, .. }
                | Effect::Authorize { waits: true, .. }
                | Effect::Ask { .. }
        );
        Ok(Self::Perform {
            ticket,
            effect: Box::new(operation(effect, parent, EffectId(step.ticket.0))?),
            waiting,
        })
    }

    fn publish(value: Publication<'_>) -> Result<Self, WireFault> {
        Ok(Self::Return(match value {
            Publication::Completed { result, .. } => result.outcome(),
            Publication::Rejected { code, message, .. } => Err(CodeModeError::new(code, message)),
            Publication::Fatal { .. } | Publication::ToolFailed { .. } => Err(CodeModeError::internal()),
            Publication::Step { .. } => return Err(WireFault::Run(Fault::CompletionKind)),
        }))
    }
}

fn operation(effect: Effect<'_>, parent: &Parent, id: EffectId) -> Result<run_engine::Effect, WireFault> {
    use run_engine::Effect::*;
    let (turn, step) = parent.place;
    let slot = parent.slot;
    Ok(match effect {
        Effect::Prepare { call, tool } => PrepareTool {
            id,
            slot,
            call: call.clone(),
            tool,
            turn,
            step,
            exclusive_program: false,
            mode: None,
            mode_if_matched: Vec::new(),
            pipeline: None,
        },
        Effect::Authorize { actions, .. } => ToolPolicy { id, slot, actions },
        Effect::Checkpoint { args, call } => CheckpointTool {
            id,
            slot,
            args,
            call: call.clone(),
        },
        Effect::Execute {
            args, timeout, around, ..
        } => execute(parent, id, (args, timeout, around)),
        Effect::Review {
            args,
            hook,
            callbacks,
            result,
        } => ToolAfter {
            id,
            slot,
            args,
            hook,
            policies: callbacks.to_vec(),
            result: Box::new(result.clone()),
            cut: false,
        },
        Effect::Ask { request, timeout_ms } => UserInput {
            id,
            slot,
            request: Box::new(request.clone()),
            timeout_ms,
        },
        Effect::Answer { .. } => UserInputWait { id, slot },
        Effect::ExecutePlain { .. } => return Err(WireFault::Run(Fault::CompletionKind)),
    })
}

fn execute(
    parent: &Parent,
    id: EffectId,
    (args, timeout, around): (
        run_engine::tool_batch::HostValueId,
        Option<run_engine::tool_deadline::ToolDeadline>,
        &[run_engine::authorization::PolicyId],
    ),
) -> run_engine::Effect {
    let (turn, step) = parent.place;
    let slot = parent.slot;
    run_engine::Effect::StartTool {
        id,
        slot,
        args,
        turn,
        step,
        deadline: timeout,
        settle: Some(vec![slot]),
        retain: Some(true),
        action: Launch {
            program: None,
            wrapped: !around.is_empty(),
        },
        around: (!around.is_empty()).then(|| around.to_vec()),
    }
}

impl From<retained::Schema> for NestedSchema {
    fn from(schema: retained::Schema) -> Self {
        match schema {
            retained::Schema::Validated => Self::Validated,
            retained::Schema::Unchecked => Self::Unchecked,
        }
    }
}

impl result::Output {
    pub(in crate::run_engine::program) fn outcome(self) -> Result<NestedToolResult, CodeModeError> {
        match self {
            Self::Available(value) => Ok(NestedToolResult {
                value: value.value,
                schema: value.schema.into(),
                handle: value.handle,
                retain_refused: value.retain_refused.map(RetainRefused::from),
            }),
            Self::Refused { code, message, .. } => Err(CodeModeError::new(code, message)),
        }
    }
}

impl Work {
    pub(in crate::run_engine::program) fn sources(&self) -> std::collections::BTreeMap<String, retained::Definition> {
        self.allowed
            .iter()
            .filter_map(|(name, tool)| Some((name.clone(), tool.definition?)))
            .collect()
    }
    pub(in crate::run_engine::program) fn parent_call(&self) -> &str {
        &self.parent.call
    }
}
