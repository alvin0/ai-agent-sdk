//! Install the final result and build the notice from the same outcome.
use super::{Fault, ManagedMembers, ResultRecord, Status, Trigger, WorkerId, WorkerTerminal};
use crate::{
    agent_loop::run_errors,
    run_engine::{ModelFailure, Reason, session::host_member_outcome::Status as OutcomeStatus},
    team::settlement_queue::{Report, Status as ReportStatus},
};

impl ManagedMembers {
    /// The agent that still tells the lead about its end after the worker has left the team.
    pub(in crate::run_engine::session) fn leaving(&self, id: WorkerId) -> Option<[String; 2]> {
        let row = &self.worker(id).filter(|worker| worker.answers_input())?.registration;
        Some([row.name.clone(), row.agent_id.clone()])
    }

    pub(in crate::run_engine::session) fn cancelled_report(&mut self, id: WorkerId) -> Result<Option<Report>, Fault> {
        let worker = self.worker_mut(id)?;
        if !matches!(worker.closing, Some(Status::Pending | Status::Running)) {
            return Ok(None);
        }
        let error = "Worker cancelled".to_owned();
        worker.failure_status = Some(OutcomeStatus::Cancelled);
        worker.error = Some(error.clone());
        Ok(Some(Report {
            id: worker.receipt(id),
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

    /// Whether the worker is at the task of its spawn, and not at a later input.
    pub(in crate::run_engine::session) fn at_task(&self, id: WorkerId) -> bool {
        self.worker(id).is_some_and(|worker| worker.trigger == Trigger::Task)
    }

    pub(in crate::run_engine::session) fn redirected_report(
        &self,
        id: WorkerId,
        text: String,
    ) -> Result<Report, Fault> {
        let worker = self.worker(id).ok_or(Fault::UnknownWorker)?;
        Ok(Report {
            id: worker.receipt(id),
            worker: worker.registration.name.clone(),
            status: ReportStatus::Cancelled,
            text,
            error: Some("work redirected".into()),
            structured: None,
        })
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
        let failure = self.failure(id, &mut outcome);
        self.queue.settle(id, ended(failure.as_ref()))?;
        let report = self.record_outcome(id, outcome, failure)?;
        let worker = self.worker_mut(id)?;
        worker.previous = None;
        worker.publish_dependency_evidence();
        Ok(Some(report))
    }

    /// A message came too late for this run. The worker runs again and reports only then.
    pub(in crate::run_engine::session) fn resume(
        &mut self,
        id: WorkerId,
        mut outcome: WorkerTerminal,
    ) -> Result<(Status, bool, Report), Fault> {
        let failure = self.failure(id, &mut outcome);
        let status = ended(failure.as_ref());
        let report = self.record_outcome(id, outcome, failure)?;
        let usable = status == Status::Completed && self.batch_usable(id);
        let worker = self.worker_mut(id)?;
        worker.publish_dependency_evidence();
        worker.previous = Some(worker.retire(id, Some(report.clone())));
        worker.trigger = Trigger::Message;
        worker.status = Status::Running;
        worker.reruns = worker.reruns.checked_add(1).ok_or(Fault::InvalidTransition)?;
        self.queue.release(id);
        self.hold_dependents(id, true);
        Ok((status, usable, report))
    }

    fn failure(&self, id: WorkerId, outcome: &mut WorkerTerminal) -> Option<String> {
        if let Some(ms) = outcome.timeout_ms {
            if self.worker(id)?.trigger == Trigger::Input {
                return Some(super::super::team_sessions::resident::WORKER_TIMEOUT_TEXT.into());
            }
            return Some(crate::team::worker::deadline_message(&ms.to_string()));
        }
        let ended = outcome.error.take();
        ended.or_else(|| match self.worker(id)?.trigger {
            Trigger::Task => failure_message(outcome, self.require_worker_text),
            Trigger::Input => failure_message(outcome, false),
            Trigger::Message => outcome.refused(),
        })
    }

    fn record_outcome(
        &mut self,
        id: WorkerId,
        mut outcome: WorkerTerminal,
        failure: Option<String>,
    ) -> Result<Report, Fault> {
        let structured = outcome.structured.take();
        let worker = self.worker_mut(id)?;
        worker.status = ended(failure.as_ref());
        worker.host_outcome = None;
        worker.error.clone_from(&failure);
        let first = worker.trigger == Trigger::Task;
        let timed_out = outcome.timeout_ms.is_some();
        worker.failure_status = failure.as_ref().map(|_| match (timed_out, &outcome.reason) {
            (true, _) if first => OutcomeStatus::Timeout,
            (false, Reason::Aborted) => OutcomeStatus::Cancelled,
            _ => OutcomeStatus::Failed,
        });
        let started = !matches!(&outcome.reason, Reason::Error { failure } if failure.code == ModelFailure::HANDOFF);
        // Only the first run has a status and gives no data when it fails.
        worker.failure_status = worker
            .failure_status
            .filter(|status| (first && started) || !matches!(status, OutcomeStatus::Failed));
        let kept = failure.is_none()
            || match worker.trigger {
                Trigger::Task => !crate::provider_http::policy::js_trim(&outcome.text).is_empty(),
                Trigger::Input => outcome.returned(),
                Trigger::Message => !outcome.text.is_empty(),
            };
        if first && !kept {
            outcome.text.clear();
        }
        let receipt = worker.receipt(id);
        worker.result = kept.then(|| ResultRecord {
            receipt,
            worker: worker.registration.name.clone(),
            agent_id: worker.registration.agent_id.clone(),
            conversation_id: worker.registration.conversation_id.clone(),
            text: outcome.text.clone(),
            structured: structured.filter(|_| failure.is_none() || !first),
            succeeded: failure.is_none() && (outcome.completed || !first),
        });
        let report_status = if timed_out && first {
            ReportStatus::Timeout
        } else if failure.is_some() {
            ReportStatus::Failed
        } else {
            ReportStatus::Completed
        };
        Ok(Report {
            id: receipt,
            worker: worker.registration.name.clone(),
            status: report_status,
            text: outcome.text,
            error: failure,
            structured: worker.result.as_ref().and_then(|result| result.structured.clone()),
        })
    }
}

fn ended(failure: Option<&String>) -> Status {
    failure.map_or(Status::Completed, |_| Status::Failed)
}

impl WorkerTerminal {
    /// Why the answer of a run that the team started does not count. A deep agent, for example, ends
    /// without its self-check. A member that waits for others has not failed.
    pub(in crate::run_engine::session) fn refused(&self) -> Option<String> {
        let accepted = match self.reason {
            _ if self.yielded => true,
            Reason::MaxTokens | Reason::UsageUnavailable { .. } => false,
            Reason::Completed | Reason::ConcludedByTool { .. } | Reason::BudgetExhausted { .. } => self.completed,
            _ => return failure_message(self, false),
        };
        (!accepted).then(|| format!("member run did not complete ({})", self.reason.name()))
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
