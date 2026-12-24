//! Install the final result and build the notice from the same outcome.
use super::{Fault, ManagedMembers, ResultRecord, Status, WorkerId, WorkerTerminal};
use crate::{
    agent_loop::run_errors,
    run_engine::{Reason, session::host_member_outcome::Status as OutcomeStatus},
    team::settlement_queue::{Report, Status as ReportStatus},
};

impl ManagedMembers {
    pub(in crate::run_engine::session) fn cancelled_report(&mut self, id: WorkerId) -> Result<Option<Report>, Fault> {
        let worker = self.worker_mut(id)?;
        if !matches!(worker.closing, Some(Status::Pending | Status::Running)) {
            return Ok(None);
        }
        let error = "Worker cancelled".to_owned();
        worker.failure_status = Some(OutcomeStatus::Cancelled);
        worker.error = Some(error.clone());
        Ok(Some(Report {
            id: worker.generation.receipt(id),
            worker: worker.registration.name.clone(),
            status: ReportStatus::Cancelled,
            text: worker
                .result
                .as_ref()
                .map_or_else(String::new, |result| result.text.clone()),
            error: Some(error),
            structured: None,
        }))
    }

    pub(in crate::run_engine::session) fn settle(
        &mut self,
        id: WorkerId,
        mut outcome: WorkerTerminal,
    ) -> Result<Option<Report>, Fault> {
        if self.worker(id).ok_or(Fault::UnknownWorker)?.closing.is_some() {
            self.close(id)?;
            return Ok(None);
        }
        let failure = outcome.timeout_ms.map_or_else(
            || {
                let ended = outcome.error.take();
                ended.or_else(|| failure_message(&outcome, self.require_worker_text))
            },
            |ms| Some(crate::team::worker::deadline_message(&ms.to_string())),
        );
        let status = if failure.is_some() {
            Status::Failed
        } else {
            Status::Completed
        };
        self.queue.settle(id, status)?;
        let structured = outcome.structured.take();
        let worker = self.worker_mut(id)?;
        worker.status = status;
        worker.host_outcome = None;
        worker.error.clone_from(&failure);
        worker.failure_status = failure.as_ref().map(|_| match (outcome.timeout_ms, &outcome.reason) {
            (Some(_), _) => OutcomeStatus::Timeout,
            (None, Reason::Aborted) => OutcomeStatus::Cancelled,
            (None, _) => OutcomeStatus::Failed,
        });
        let has_partial = !crate::provider_http::policy::js_trim(&outcome.text).is_empty();
        let receipt = worker.generation.receipt(id);
        worker.result = (failure.is_none() || has_partial).then(|| ResultRecord {
            receipt,
            worker: worker.registration.name.clone(),
            agent_id: worker.registration.agent_id.clone(),
            conversation_id: worker.registration.conversation_id.clone(),
            text: outcome.text.clone(),
            structured: if failure.is_none() { structured } else { None },
            succeeded: failure.is_none() && outcome.completed,
        });
        worker.publish_dependency_evidence();
        let report_status = if outcome.timeout_ms.is_some() {
            ReportStatus::Timeout
        } else if failure.is_some() {
            ReportStatus::Failed
        } else {
            ReportStatus::Completed
        };
        Ok(Some(Report {
            id: receipt,
            worker: worker.registration.name.clone(),
            status: report_status,
            text: outcome.text,
            error: failure,
            structured: worker.result.as_ref().and_then(|result| result.structured.clone()),
        }))
    }
}

fn failure_message(outcome: &WorkerTerminal, require_text: bool) -> Option<String> {
    let message = match &outcome.reason {
        Reason::Error { failure } => &failure.message,
        Reason::HistoryLimit { message } => message,
        Reason::UsageUnavailable { .. } => "the provider reported no usage for a billed call",
        Reason::MaxTokens => "the model stopped at its output limit",
        Reason::BudgetExhausted { budget, .. } if !outcome.completed => {
            return Some(format!(
                "the run stopped at its {} limit before completing the task",
                budget.label()
            ));
        }
        Reason::Aborted => "the run was aborted",
        Reason::EventBufferOverflow => run_errors::EVENT_BUFFER_OVERFLOW,
        Reason::HostFailure { .. } => run_errors::UNKNOWN,
        Reason::Completed | Reason::ConcludedByTool { .. } | Reason::BudgetExhausted { .. }
            if require_text && crate::provider_http::policy::js_trim(&outcome.text).is_empty() =>
        {
            "it produced no answer"
        }
        Reason::Completed | Reason::ConcludedByTool { .. } | Reason::BudgetExhausted { .. } => return None,
    };
    Some(message.to_owned())
}
