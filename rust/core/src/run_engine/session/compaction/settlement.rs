//! Complete a checkpoint once, then let the carrier publish the result.
use super::{
    ActiveCompaction, Attempt, Fault, JsonSession, MaintenanceReceipt, ModelFailure, ModelRecord, Publication, Stamp,
    Summary, WireFault,
};
use crate::run_engine::protocol::Maintenance;

type Outcome = (Publication<'static>, Maintenance);

impl JsonSession {
    pub(super) fn complete_summary(
        &mut self,
        stamp: &Stamp,
        report: Option<Box<ModelRecord>>,
    ) -> Result<String, WireFault> {
        let (result, event) = self.settle_summary(stamp, report)?;
        if let Publication::Done {
            hook: Some(hook),
            checkpoint,
            ..
        } = &result
        {
            self.remember_post_hook(&checkpoint.compaction_id, hook);
        }
        self.publish_maintenance(&result, event, stamp)
    }

    pub(super) fn summary_failed(
        &mut self,
        attempt: Attempt,
        stamp: &Stamp,
        failure: ModelFailure,
    ) -> Result<String, WireFault> {
        let (result, event) = self.failed_summary(attempt, stamp, failure);
        self.publish_maintenance(&result, event, stamp)
    }
    pub(super) fn settle_summary(
        &mut self,
        stamp: &Stamp,
        model_report: Option<Box<ModelRecord>>,
    ) -> Result<Outcome, WireFault> {
        let active = self.compaction.take().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let ActiveCompaction {
            summary,
            provider,
            model,
            attempt,
            plan,
            generation,
            ..
        } = *active;
        let (summary, usage) = match summary.finish_summary() {
            Ok(facts) => facts,
            Err(error) => return Ok(self.failed_summary(attempt, stamp, *error)),
        };
        let result = self.publish_compaction(
            (attempt.id.clone(), plan, generation != self.log.generation()),
            Summary {
                summary,
                provider,
                model,
                usage: usage.map(Box::new),
            },
            &stamp.at,
        );
        match result {
            Ok(checkpoint) => {
                self.sync_compacted_history();
                self.record_maintenance_receipt(checkpoint.receipt());
                let notice = attempt.completed(&checkpoint);
                let hook = self.compact_wave(attempt.trigger, true);
                Ok((
                    Publication::Done {
                        hook,
                        checkpoint: Box::new(checkpoint),
                        model_report,
                    },
                    notice,
                ))
            }
            Err(WireFault::Run(Fault::InvalidHistoryContent { message })) => {
                let mut reply = self.failed_summary(attempt, stamp, ModelFailure::summary_failure(&message));
                if let Publication::Failed { failure } = &mut reply.0 {
                    failure.type_error = true;
                }
                Ok(reply)
            }
            Err(error) => Ok(self.failed_summary(attempt, stamp, ModelFailure::summary_failure(&error.to_string()))),
        }
    }

    pub(super) fn failed_summary(&mut self, attempt: Attempt, stamp: &Stamp, failure: ModelFailure) -> Outcome {
        let notice = attempt.failed(&failure.message);
        let _ = self.compaction_failed(attempt.id, stamp.at.clone(), failure.message.clone());
        self.record_maintenance_receipt(MaintenanceReceipt::Failed);
        self.report_failed_summary();
        (
            Publication::Failed {
                failure: failure.into(),
            },
            notice,
        )
    }
}
