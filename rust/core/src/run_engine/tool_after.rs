//! Publish tool results in model order with one user callback chain per result.
use super::tool_result::spill::{Overflow, Record, Request};
use super::{
    Fault, ModelFailure, SlotId, ToolCall, ToolResult,
    authorization::PolicyId,
    thrown::{self, Thrown},
    tool_batch::HostValueId,
    tool_post::Decision,
};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Review {
    Return {
        value: Decision,
    },
    Throw(Thrown),
    /// A lifecycle hook that saw the result asked to stop the run.
    #[serde(skip)]
    Stopped(String),
}

/// How far the call of a row got.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stage {
    Open,
    /// The batch or the time of the call ends before this result. The callbacks hear that the call
    /// was cut off, and nobody reads their answer.
    Cut,
    /// The run ends before anybody heard of the call.
    Unheard,
}

pub(super) struct ResultRow {
    pub(super) call: ToolCall,
    pub(super) admitted: bool,
    /// The interceptors of the application do not review a control.
    pub(super) control: bool,
    pub(super) budget_declined: bool,
    pub(super) result: ToolResult,
    pub(super) capability: Option<(SlotId, HostValueId)>,
    /// The error that ends the run unless the review replaces the result.
    pub(super) unshared: Option<Box<Thrown>>,
    pub(super) stage: Stage,
}

impl ResultRow {
    /// The result of a call that an abort cut off.
    pub(super) fn cut(call: ToolCall, admitted: bool, stage: Stage, result: ToolResult) -> Self {
        Self {
            call,
            admitted,
            control: false,
            budget_declined: false,
            result,
            capability: None,
            unshared: None,
            stage,
        }
    }
}

pub(super) struct PostBatch {
    pending: VecDeque<ResultRow>,
    policies: Vec<PolicyId>,
    active: Option<ResultRow>,
    pending_spill: Option<(Box<ResultRow>, Overflow)>,
    pending_render: Option<Box<ResultRow>>,
}

pub(super) enum Next {
    Publish(Box<ResultRow>),
    Wait {
        name: String,
        args: HostValueId,
        slot: SlotId,
        policies: Vec<PolicyId>,
        result: Box<ToolResult>,
        cut: bool,
    },
    Failed(Box<ResultRow>, Thrown),
    Done,
}

impl PostBatch {
    pub(super) fn new(rows: Vec<ResultRow>, policies: Vec<PolicyId>) -> Self {
        Self {
            pending: rows.into(),
            policies,
            active: None,
            pending_spill: None,
            pending_render: None,
        }
    }

    /// The call whose hooks run.
    pub(super) fn waiting(&self) -> Option<&ToolCall> {
        self.active.as_ref().map(|row| &row.call)
    }

    /// Take the calls without a published result. The callbacks that heard of a result already
    /// hear nothing more.
    pub(super) fn cut_off(&mut self, heard: bool) -> Vec<ResultRow> {
        let mut active = self.active.take();
        if let Some(row) = active.as_mut().filter(|_| heard) {
            row.capability = None;
        }
        let mut reviewed = self.pending_render.take().map(|row| *row);
        reviewed = reviewed.or_else(|| self.pending_spill.take().map(|(row, _)| *row));
        if let Some(row) = &mut reviewed {
            row.capability = None;
        }
        active
            .into_iter()
            .chain(reviewed)
            .chain(self.pending.drain(..))
            .collect()
    }

    /// Whether the callbacks that run now hear of a cancelled call.
    pub(super) fn reviews_cut(&self) -> bool {
        self.active.as_ref().is_some_and(|row| row.stage == Stage::Cut)
    }

    /// The run ends on an error, so nobody hears of the calls behind it.
    pub(super) fn forget_unheard(&mut self) {
        self.pending.retain(|row| row.stage != Stage::Unheard);
    }

    pub(super) fn next(&mut self) -> Result<Next, Fault> {
        if self.active.is_some() || self.pending_spill.is_some() || self.pending_render.is_some() {
            return Err(Fault::CompletionKind);
        }
        let Some(row) = self.pending.pop_front() else {
            return Ok(Next::Done);
        };
        let Some((slot, args)) = row.capability else {
            return Ok(Next::Publish(Box::new(row)));
        };
        let result = Box::new(row.result.clone());
        let name = row.call.tool_name.clone();
        let policies = if row.control { Vec::new() } else { self.policies.clone() };
        let cut = row.stage == Stage::Cut;
        self.active = Some(row);
        Ok(Next::Wait {
            name,
            args,
            slot,
            policies,
            result,
            cut,
        })
    }

    /// Cancel each call that still waits for its review.
    pub(super) fn cut_pending(&mut self, result: &ToolResult) {
        for row in &mut self.pending {
            row.result = result.clone();
            row.unshared = None;
            row.stage = Stage::Cut;
        }
    }

    pub(super) fn store_rendering(&mut self, row: Box<ResultRow>) {
        self.pending_render = Some(row);
    }

    pub(super) fn ready_rendered(&mut self, text: Option<String>) -> Result<Box<ResultRow>, Fault> {
        let mut row = self.pending_render.take().ok_or(Fault::CompletionKind)?;
        row.result.accept_rendered_error(text);
        Ok(row)
    }

    pub(super) fn start_spill(&mut self, row: Box<ResultRow>, overflow: Overflow) -> Request {
        let request = Request {
            text: overflow.text.clone(),
            call_id: row.call.call_id.clone(),
            tool_name: row.call.tool_name.clone(),
        };
        self.pending_spill = Some((row, overflow));
        request
    }

    pub(super) fn finish_spill(&mut self, record: Option<Record>) -> Result<Box<ResultRow>, Fault> {
        let (mut row, overflow) = self.pending_spill.take().ok_or(Fault::CompletionKind)?;
        row.result = row.result.finish_output_overflow(overflow, record);
        Ok(row)
    }

    /// The time of the call passed before a callback heard of its result.
    pub(super) fn cut_late(&mut self, slot: SlotId, result: ToolResult) -> Result<Next, Fault> {
        let mut row = self.take_review_row(slot)?;
        row.result = result;
        row.unshared = None;
        row.stage = Stage::Cut;
        self.pending.push_front(row);
        self.next()
    }

    pub(super) fn timed_out(&mut self, slot: SlotId, result: ToolResult) -> Result<Next, Fault> {
        let mut row = self.take_review_row(slot)?;
        row.result = result;
        Ok(Next::Publish(Box::new(row)))
    }

    fn take_review_row(&mut self, slot: SlotId) -> Result<ResultRow, Fault> {
        if self
            .active
            .as_ref()
            .and_then(|row| row.capability)
            .is_none_or(|(expected, _)| slot != expected)
        {
            return Err(Fault::CompletionOrder);
        }
        self.active.take().ok_or(Fault::CompletionKind)
    }

    pub(super) fn resume(&mut self, slot: SlotId, review: Review) -> Result<Next, Fault> {
        let mut row = self.take_review_row(slot)?;
        match review {
            Review::Throw(thrown) if row.stage == Stage::Cut && thrown.ignored_abort() => {
                return Ok(Next::Failed(Box::new(row), thrown));
            }
            _ if row.stage == Stage::Cut => (),
            Review::Return { value } => {
                if let (Decision::Accept | Decision::Accepted { .. }, Some(thrown)) = (&value, row.unshared.take()) {
                    return Ok(Next::Failed(Box::new(row), *thrown));
                }
                row.result = value.apply(row.result)?;
            }
            Review::Throw(thrown) => return Ok(Next::Failed(Box::new(row), thrown)),
            Review::Stopped(message) => {
                row.unshared = None;
                row.result = thrown::failed(ModelFailure::HOOK_STOP, message).project(true)?;
            }
        }
        Ok(Next::Publish(Box::new(row)))
    }
}
