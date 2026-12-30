//! Apply a summary stream receipt or return its terminal report.
use super::{
    Fault, JsonSession, MaintenanceReceipt, ModelRecord, Publication, Stamp, WireFault, decode, manual, operation,
};
use crate::run_engine::observation::{LeaseReceipt, wave::Replies};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    late: Option<super::host::Late>,
    setting: Option<super::host::Setting>,
    routing: Option<super::host::Routing>,
    prepared: Option<super::host::Prepared>,
    hook: Option<crate::run_engine::lifecycle_hooks::dispatch::Reply>,
    id: String,
    stamp: Stamp,
    batch: Option<Box<serde_json::value::RawValue>>,
    failure: Option<String>,
    #[serde(default)]
    aborted: bool,
    model_report: Option<ModelRecord>,
    estimated_usage: Option<super::super::usage_policy::Reply>,
    terminal: Option<manual::Terminal>,
    manual: Option<operation::Step>,
    observations: Option<Replies>,
    provider_sequence: Option<LeaseReceipt>,
}

impl JsonSession {
    pub(super) fn record_maintenance_receipt(&mut self, receipt: MaintenanceReceipt) {
        if let Some(active) = &mut self.active {
            active.compaction_accounting.settle(&receipt);
            active.run.maintenance_receipt = Some(receipt);
        }
    }

    fn compaction_observer(&mut self) -> Result<&mut super::super::observe::Run, WireFault> {
        match &mut self.active {
            Some(active) => active.observation.as_deref_mut(),
            None => self.operation.as_deref_mut().and_then(operation::Manual::observer),
        }
        .ok_or(WireFault::Run(Fault::CompletionOrder))
    }

    pub(super) fn close_summary_lease(&mut self, receipt: Option<LeaseReceipt>) -> Result<(), WireFault> {
        if let Some(receipt) = receipt {
            self.compaction_observer()?.receive_model(receipt, None)?;
        }
        Ok(())
    }

    pub fn commit_compaction(&mut self, encoded: &str) -> Result<String, WireFault> {
        self.commit_summary_packet(encoded, None)
    }

    pub(super) fn commit_summary_packet(
        &mut self,
        encoded: &str,
        owner: Option<super::SummaryOwner<'_>>,
    ) -> Result<String, WireFault> {
        let receipt: Receipt = decode(encoded)?;
        use super::Stage;
        let stage = if receipt.observations.is_some() {
            self.compaction_stage
        } else if receipt.prepared.is_some() {
            Stage::Prepared
        } else if receipt.hook.is_some() && self.compact_hook.as_ref().is_some_and(|hook| hook.candidate.is_some()) {
            Stage::Selection
        } else if receipt.estimated_usage.is_some() {
            Stage::Estimated
        } else if receipt.batch.is_some() {
            Stage::Stream
        } else if receipt.failure.is_some() {
            Stage::Failed
        } else {
            Stage::Direct
        };
        let packet = self.apply_compaction(receipt, owner)?;
        self.compaction_stage = stage;
        Ok(packet)
    }

    fn apply_compaction(
        &mut self,
        receipt: Receipt,
        owner: Option<super::SummaryOwner<'_>>,
    ) -> Result<String, WireFault> {
        if let Some(late) = receipt.late {
            return late.diagnostic();
        }
        if receipt.aborted && receipt.failure.is_none() && receipt.hook.is_none() {
            return Err(WireFault::Run(Fault::CompletionKind));
        }
        if receipt.setting.is_some()
            || receipt.routing.is_some()
            || receipt.prepared.is_some()
            || receipt.hook.is_some()
        {
            if receipt.batch.is_some()
                || receipt.failure.is_some()
                || receipt.model_report.is_some()
                || receipt.estimated_usage.is_some()
                || receipt.terminal.is_some()
                || receipt.observations.is_some()
                || receipt.provider_sequence.is_some()
            {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return match (receipt.hook, receipt.routing, receipt.prepared, receipt.setting) {
                (None, None, None, Some(setting)) => setting.admit(),
                (Some(reply), None, None, None) => self.resume_compact_hook(&receipt.id, reply, receipt.aborted),
                (None, Some(routing), None, None) => routing.resolve(&receipt.id),
                (None, None, Some(prepared), None) => {
                    self.admit_prepared(&receipt.id, prepared, (owner, &receipt.stamp))
                }
                _ => Err(WireFault::Run(Fault::CompletionKind)),
            };
        }
        self.commit_summary_receipt(receipt)
    }

    fn commit_summary_receipt(&mut self, receipt: Receipt) -> Result<String, WireFault> {
        if let Some(step) = receipt.manual {
            return self.step_operation((&receipt.id, &receipt.stamp), step);
        }
        if let Some(terminal) = receipt.terminal {
            if receipt.batch.is_some()
                || receipt.failure.is_some()
                || receipt.estimated_usage.is_some()
                || receipt.observations.is_some()
                || receipt.provider_sequence.is_some()
            {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return self.manual_terminal(manual::Finished {
                id: receipt.id,
                ended: receipt.stamp,
                terminal,
                calls: receipt.model_report.into_iter().collect(),
            });
        }
        if let Some(replies) = receipt.observations {
            if receipt.batch.is_some()
                || receipt.failure.is_some()
                || receipt.estimated_usage.is_some()
                || receipt.model_report.is_some()
                || receipt.provider_sequence.is_some()
            {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return self
                .compaction_observer()?
                .resume_compaction(&receipt.id, &receipt.stamp, replies);
        }
        self.submit_summary(receipt)
    }

    fn submit_summary(&mut self, receipt: Receipt) -> Result<String, WireFault> {
        let active = self.compaction.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if active.attempt.id != receipt.id || active.generation != self.log.caller_generation()? {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        let Receipt {
            id,
            stamp,
            batch,
            failure,
            model_report,
            estimated_usage,
            provider_sequence,
            ..
        } = receipt;
        if let Some(receipt) = estimated_usage {
            if batch.is_some() || failure.is_some() || model_report.is_some() || provider_sequence.is_some() {
                return Err(WireFault::Run(Fault::CompletionKind));
            }
            return self.accept_summary_usage(receipt, &stamp);
        }
        match (batch, failure) {
            (None, Some(message)) => {
                self.close_summary_lease(provider_sequence)?;
                let active = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
                let notice = active.attempt.failed(&message);
                self.compaction_failed(id, stamp.at.clone(), message)?;
                self.record_maintenance_receipt(MaintenanceReceipt::Failed);
                self.count_failed_summary(active.pending_usage.or(model_report));
                self.report_failed_summary();
                self.publish_maintenance(&Publication::Cancelled, notice, &stamp)
            }
            (Some(batch), None) => self.accept_summary_batch(&stamp, (batch.get(), model_report, provider_sequence)),
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }
}
