//! A summary receipt can update only the transcript that selected its plan.
mod accounting;
mod catalog;
pub use catalog::CompactionCatalog;
mod automatic;
mod review;
pub use automatic::{Maintenance, SummaryAction, SummaryHook, SummaryRead};
mod fault;
mod settlement;
pub(super) use accounting::Accounting;
mod delivery;
pub(super) use delivery::Stage;
mod hooks;
mod host;
pub(super) use hooks::PendingHook;
mod journal;
mod manual;
mod notify;
mod operation;
pub(super) use operation::Manual;
mod foreground;
mod plan_phase;
mod policy;
mod receipt;
mod resident;
mod standalone;
pub use foreground::{CompactionEvent, CompactionStep};
pub use resident::{Compacted, Summarizing};
pub use standalone::{CompactionDecision, JournalLoan, select_compactable_prefix};
mod manual_usage;
mod selection;
mod usage;
use super::{JsonSession, Stamp, team_sessions::SummaryOwner};
use crate::run_engine::message_id::message_id;
use crate::{
    model::{Message, ToolDefinition},
    run_engine::{
        CompactionStatus, CompactionTrigger, Completion, Fault, HistoryEvent, ModelFailure, compaction_cost,
        compaction_plan::{Checkpoint, Plan, Summary},
        history_log::Write,
        history_surface::{Operation, Replacement},
        maintenance_rounds::{Checkpoint as MaintenanceCheckpoint, Receipt as MaintenanceReceipt},
        observation::LeaseReceipt,
        report::ModelRecord,
        turn::{ModelLimits, Round},
        wire::{WireFault, decode, encode},
    },
};
use fault::{cost_fault, invalid_plan, plan_fault};
use host::SummaryRequest;
use journal::checkpoint_message;
use notify::Attempt;
use serde::{Deserialize, Serialize};

pub(in crate::run_engine) struct ActiveCompaction {
    plan: Plan,
    attempt: Attempt,
    provider: String,
    model: String,
    summary: Round,
    generation: u32,
    pending_usage: Option<ModelRecord>,
    closed_stream: Option<String>,
    manual_bill: Option<(crate::run_engine::agent::Usage, bool)>,
    request_bytes: usize,
    request_limit: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    id: String,
    trigger: CompactionTrigger,
    provider: String,
    model: String,
    summary_limits: ModelLimits,
    generation: Option<selection::SummaryLimits>,
    stamp: Stamp,
    system: Option<String>,
    #[serde(default)]
    tools: Vec<ToolDefinition>,
    #[serde(skip)]
    pins: Vec<std::sync::Arc<Message>>,
    limits: Limits,
    max_summary_input_chars: u64,
    max_summary_request_bytes: Option<u64>,
    max_summary_request_chars: u64,
    max_tool_result_chars: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limits {
    context: Option<[f64; 2]>,
    max_input_tokens: Option<f64>,
    threshold_ratio: f64,
    retain_tokens: Option<f64>,
    retain_ratio: f64,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Publication<'a> {
    Pull,
    CloseSummary {
        failure: host::Failure,
    },
    #[serde(rename = "estimateUsage")]
    EstimateUsage {
        report: &'a ModelRecord,
        milliseconds: u32,
    },
    Failed {
        failure: host::Failure,
    },
    Done {
        #[serde(skip_serializing_if = "Option::is_none")]
        hook: Option<hooks::Hook>,
        checkpoint: Box<Checkpoint>,
        #[serde(rename = "modelReport", skip_serializing_if = "Option::is_none")]
        model_report: Option<Box<ModelRecord>>,
    },
    Cancelled,
}

impl JsonSession {
    pub fn can_compact(&self) -> bool {
        let available = self
            .active
            .as_ref()
            .is_none_or(|active| active.run.maintenance_trigger().is_some());
        available
            && CompactionDecision::idle(self.compact_hook.is_some(), self.compaction.is_some())
            && self.log.surface().nth(1).is_some()
    }

    pub fn select_compaction(&mut self, encoded: &str) -> Result<String, WireFault> {
        let request = policy::admit(encoded)?;
        if request.provider.is_empty() || request.model.is_empty() || !request.summary_limits.valid() {
            return Err(WireFault::Run(Fault::InvalidConfig));
        }
        if self.compact_hook.is_some()
            || self.compaction.is_some()
            || self
                .active
                .as_ref()
                .is_some_and(|active| active.run.maintenance_trigger() != Some(request.trigger))
        {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        if self.log.caller.is_some() && self.log.caller_surface()?.len() < 2 {
            return encode(&Option::<SummaryRequest>::None);
        }
        if self.log.surface().nth(1).is_none() {
            return encode(&Option::<SummaryRequest>::None);
        }
        let estimate = self.request_estimate(&request)?;
        if !estimate.triggered(&request, self) {
            return encode(&Option::<SummaryRequest>::None);
        }
        if let Some(hook) = self.compact_wave(request.trigger, false) {
            return self.pause_compact(hook, request, estimate);
        }
        self.start_summary(request, estimate, String::new())
    }

    fn start_summary(
        &mut self,
        request: Request,
        estimate: plan_phase::Estimate,
        instructions: String,
    ) -> Result<String, WireFault> {
        let stamp = request.stamp.clone();
        let prepared = self.prepare_summary(request, estimate, |selected, request| {
            let summary = SummaryRequest::new(selected, request, instructions)?;
            let bytes = summary.width();
            Ok((summary, bytes))
        })?;
        let Some((summary_request, notice)) = prepared else {
            return encode(&Option::<SummaryRequest>::None);
        };
        self.publish_maintenance(&summary_request, notice, &stamp)
    }

    fn prepare_summary<T>(
        &mut self,
        request: Request,
        mut estimate: plan_phase::Estimate,
        project: impl FnOnce(&[&std::sync::Arc<Message>], &Request) -> Result<(T, usize), WireFault>,
    ) -> Result<Option<(T, crate::run_engine::protocol::Maintenance)>, WireFault> {
        if self.prune_history(&request)? {
            estimate = self.request_estimate(&request)?;
        }
        let Some(plan) = self.compaction_plan(&request, &estimate)? else {
            return Ok(None);
        };
        let (summary_request, request_bytes) = project(&estimate.selected(&plan), &request)?;
        let attempt = Attempt {
            id: request.id.clone(),
            trigger: request.trigger,
            before: plan.estimated_before(),
        };
        let notice = attempt.started();
        self.log.append(vec![HistoryEvent::CompactionStart {
            compaction_id: request.id.clone(),
            trigger: request.trigger,
            at: request.stamp.at.clone(),
        }])?;
        self.compaction = Some(Box::new(ActiveCompaction {
            plan,
            attempt,
            provider: request.provider,
            model: request.model,
            summary: Round::new(request.summary_limits),
            generation: self.log.generation(),
            pending_usage: None,
            closed_stream: None,
            manual_bill: None,
            request_bytes,
            request_limit: request.max_summary_request_bytes,
        }));
        Ok(Some((summary_request, notice)))
    }

    fn accept_summary_batch(
        &mut self,
        stamp: &Stamp,
        (batch, model_report, provider_sequence): (&str, Option<ModelRecord>, Option<LeaseReceipt>),
    ) -> Result<String, WireFault> {
        let mut parts = super::decode::protected_batch(batch, true)?;
        let Some(Completion::Model {
            chunks,
            eof,
            sizes,
            id: crate::run_engine::EffectId(0),
            wait: None,
        }) = parts.pop()
        else {
            return Err(WireFault::Run(Fault::CompletionKind));
        };
        if !parts.is_empty() {
            return Err(WireFault::Run(Fault::CompletionCount));
        }
        if (model_report.is_some() || provider_sequence.is_some()) && !eof {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        if self
            .compaction
            .as_ref()
            .is_none_or(|summary| summary.pending_usage.is_some())
        {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        self.close_summary_lease(provider_sequence)?;
        let active = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        // The stream parser retains the rejection until the usage decision is settled.
        if let Some(failure) = active.summary.summary_batch((chunks, sizes)).map_err(WireFault::Run)?
            && !eof
        {
            return encode(&Publication::CloseSummary {
                failure: failure.into(),
            });
        }
        if !eof {
            return encode(&Publication::Pull);
        }
        self.admit_summary_usage(model_report, stamp)
    }
    pub(super) fn abort_maintenance(&mut self, at: &str, reason: &str) -> Result<(), WireFault> {
        if let Some(work) = self.compaction.take() {
            self.compaction_failed(work.attempt.id, at.into(), reason.into())?;
            if let Some(active) = &mut self.active {
                active.compaction_accounting.abort();
            }
        }
        Ok(())
    }

    fn record_summary_call(&mut self, report: Option<ModelRecord>) {
        if let (Some(active), Some(report)) = (&mut self.active, report) {
            active.compaction_accounting.summary(&report);
            if let Some(observer) = &mut active.observation {
                observer.merge_maintenance_model(&report);
            }
            active.model_calls.push(report.reported());
        }
    }

    /// The run goes on, but its report names the failure.
    fn report_failed_summary(&mut self) {
        if let Some(active) = &mut self.active {
            active.run.ledger.fail(None);
        }
    }

    fn sync_compacted_history(&mut self) {
        if let Some(active) = &mut self.active {
            active.run.history.clone_from(&self.history);
            active.committed_messages = self.history.len();
        }
    }

    fn compaction_memory(&self, id: &str) -> Result<Option<std::sync::Arc<Message>>, WireFault> {
        let Some((storage, policy)) = self.memory.as_ref().zip(self.memory_policy) else {
            return Ok(None);
        };
        if let Some(owner) = self.config.caller_memory {
            return super::caller_memory::render(owner, message_id(id, "memory"), policy);
        }
        storage.read(|memory| {
            memory
                .render_message(message_id(id, "memory"), policy.max_injected_chars)
                .map(|message| message.map(Into::into))
                .map_err(WireFault::Run)
        })
    }

    fn publish_compaction(
        &mut self,
        (id, plan, recheck): (String, Plan, bool),
        summary: Summary,
        at: &str,
    ) -> Result<Checkpoint, WireFault> {
        let message = checkpoint_message(&id, &summary.summary);
        let size = compaction_cost::measure(None, std::slice::from_ref(&message), &[]).map_err(cost_fault)?;
        let checkpoint_tokens = size.get(1).copied().ok_or(invalid_plan())?;
        let replacement = Replacement::explicit(plan.shadowed().to_vec()).map_err(|_| invalid_plan())?;
        let checkpoint = plan.commit(id, summary, checkpoint_tokens).map_err(plan_fault)?;
        self.log
            .append_checkpoint(checkpoint.writes(message, Operation::Replace(replacement), at), recheck)?;
        self.history = self.log.messages().cloned().collect();
        Ok(checkpoint)
    }

    fn compaction_failed(&mut self, id: String, at: String, message: String) -> Result<(), WireFault> {
        self.log
            .append(vec![HistoryEvent::CompactionEnd(crate::run_engine::EndRecord {
                compaction_id: id,
                status: CompactionStatus::Failed,
                at,
                threshold_tokens: None,
                estimated_non_compactable_tokens: None,
                backoff_reason: None,
                cooldown_steps: None,
                error: Some(message),
            })])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
