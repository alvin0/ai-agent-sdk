//! Publish tool results in model order with one user callback chain per result.
use super::tool_result::spill::{Overflow, Record, Request};
use super::{
    Fault, SlotId, ToolCall, ToolResult, authorization::PolicyId, thrown::Thrown, tool_batch::HostValueId,
    tool_post::Decision,
};
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Review {
    Return { value: Decision },
    Throw(Thrown),
}

pub(super) struct ResultRow {
    pub(super) call: ToolCall,
    pub(super) admitted: bool,
    pub(super) budget_declined: bool,
    pub(super) result: ToolResult,
    pub(super) capability: Option<(SlotId, HostValueId)>,
    /// The error that ends the run unless the review replaces the result.
    pub(super) unshared: Option<Box<Thrown>>,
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

    pub(super) fn unfinished(&mut self) -> impl Iterator<Item = ResultRow> + '_ {
        self.active
            .take()
            .into_iter()
            .chain(self.pending_render.take().map(|row| *row))
            .chain(self.pending_spill.take().map(|(row, _)| *row))
            .chain(self.pending.drain(..))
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
        self.active = Some(row);
        Ok(Next::Wait {
            name,
            args,
            slot,
            policies: self.policies.clone(),
            result,
        })
    }

    /// Give each result that still waits for its review the same outcome.
    pub(super) fn replace_pending(&mut self, result: &ToolResult) {
        for row in &mut self.pending {
            row.result = result.clone();
            row.capability = None;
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
            Review::Return { value } => {
                if let (Decision::Accept, Some(thrown)) = (&value, row.unshared.take()) {
                    return Ok(Next::Failed(Box::new(row), *thrown));
                }
                row.result = value.apply(row.result)?;
            }
            Review::Throw(thrown) => return Ok(Next::Failed(Box::new(row), thrown)),
        }
        Ok(Next::Publish(Box::new(row)))
    }
}
