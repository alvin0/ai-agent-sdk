//! Borrow an application journal only while a foreground operation is active.
use super::{
    CompactionTrigger, JsonSession, Message, Summarizing, compaction_cost, cost_fault, plan_fault, resident::Candidate,
};
use crate::run_engine::{
    History, HistorySurfaceNode, Messages,
    agent::{Error, ModelRequest, Moment, RequestTemplate, Session},
    compaction_plan::{Row, prefix},
};
use std::sync::Arc;

/// Select a complete prefix without splitting tool calls from their results.
/// The retained suffix is measured in estimated tokens. No messages are changed.
pub fn select_compactable_prefix(history: &History, retain_tokens: u32) -> Result<Vec<HistorySurfaceNode<'_>>, Error> {
    let mut view: Vec<_> = history.surface().collect();
    let messages = view.iter().map(|node| node.message.as_ref());
    let costs = compaction_cost::costs::<crate::model::ToolDefinition>(None, messages, &[]).map_err(cost_fault)?;
    let rows = view
        .iter()
        .zip(costs.into_iter().skip(1))
        .map(|(node, input_tokens)| Row {
            sequence: node.seq,
            message: node.message,
            input_tokens,
        })
        .collect::<Vec<_>>();
    view.truncate(prefix(&rows, f64::from(retain_tokens)).map_err(plan_fault)?);
    Ok(view)
}

/// Answer to the pre-compaction callback. Defaults to proceeding without changes.
#[derive(Clone, Debug, Default)]
pub enum CompactionDecision {
    /// Use the default instructions.
    #[default]
    Proceed,
    /// Append instructions to the standard handoff request.
    Instruct(String),
    /// Leave the journal untouched and do not issue a request.
    Block,
}

impl CompactionDecision {
    pub(crate) fn idle(awaiting_hook: bool, active: bool) -> bool {
        !awaiting_hook && !active
    }

    // Read the caller signal and error code only when they can change deadline attribution.
    pub(crate) fn local_timeout<E>(
        expired: bool,
        caller_cancelled: impl FnOnce() -> Result<bool, E>,
        has_code: impl FnOnce(&str) -> Result<bool, E>,
    ) -> Result<bool, E> {
        Ok(expired && !caller_cancelled()? && !has_code("MODEL_TEARDOWN_TIMEOUT")?)
    }

    /// Resolve a lifecycle reply. An absent decision allows the default summary.
    pub fn from_hook(decision: Option<&str>, instructions: Option<String>) -> Self {
        match (decision, instructions) {
            (Some("block"), _) => Self::Block,
            (_, Some(text)) => Self::Instruct(text),
            _ => Self::Proceed,
        }
    }

    fn instructions(self) -> Option<String> {
        match self {
            Self::Block => None,
            Self::Proceed => Some(String::new()),
            Self::Instruct(text) => Some(text),
        }
    }
}

/// A scoped loan of an application journal. Drop returns the journal even after cancellation.
pub struct JournalLoan<'a> {
    pub(super) state: &'a mut JsonSession,
    pub(super) progress: super::foreground::Progress,
    history: &'a mut History,
    saved: Messages,
    candidate: Option<Candidate>,
    pub(super) context: Option<[f64; 2]>,
}

impl Session {
    /// Temporarily work on a caller-owned journal while this session is idle.
    pub fn borrow_journal<'a>(&'a mut self, history: &'a mut History) -> Result<JournalLoan<'a>, Error> {
        self.check_open()?;
        let state = &mut self.state;
        std::mem::swap(state.log.as_mut(), &mut history.0);
        let saved = std::mem::take(&mut state.history);
        Ok(JournalLoan {
            state,
            history,
            saved,
            candidate: None,
            context: None,
            progress: Default::default(),
        })
    }
}

impl JournalLoan<'_> {
    /// Test admission before calling the application. Pins contribute to cost but cannot be replaced.
    pub fn select(
        &mut self,
        template: &RequestTemplate,
        clock: (String, Moment, CompactionTrigger),
        pinned: &[Arc<Message>],
    ) -> Result<Option<CompactionTrigger>, Error> {
        self.candidate = self.state.candidate(template, clock, Some((pinned, self.context)))?;
        Ok(self.candidate.as_ref().map(|pending| pending.request.trigger))
    }

    /// Apply the callback's answer before pruning or committing a start record.
    pub fn resume(&mut self, answer: CompactionDecision) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error> {
        let candidate = self
            .candidate
            .take()
            .ok_or_else(|| Error::host("no pending compaction"))?;
        let Some(instructions) = answer.instructions() else {
            return Ok(None);
        };
        let start = candidate.request.stamp.at.clone();
        let Some((model, _)) = self.state.prepare_candidate(candidate, instructions)? else {
            return Ok(None);
        };
        let mut pending = self.state.pending_stream(&model, start);
        pending.report_to(&mut self.progress);
        Ok(Some((model, pending)))
    }
}

impl Drop for JournalLoan<'_> {
    fn drop(&mut self) {
        if let Some(state) = self.state.maintenance.as_mut() {
            state.cancel();
        }
        std::mem::swap(self.state.log.as_mut(), &mut self.history.0);
        self.state.history = std::mem::take(&mut self.saved);
    }
}
