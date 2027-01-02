//! Model summary projection for compaction.
use super::{Fault, FinishMode, Round, Step, model_reply::model_finish};
use crate::memory::summary_policy::{self, Ending};
use crate::{
    model::{StreamChunk, UsageCounters},
    run_engine::ModelFailure,
};
use serde_json::Value;

impl Round {
    pub(in crate::run_engine) fn summary_end(
        &mut self,
        transport: Option<&crate::run_engine::report::transport::Transport>,
        interrupted: bool,
    ) -> Result<crate::run_engine::ModelEnd, Fault> {
        if let Some(log) = transport {
            self.accounted_usage = Some(super::Accounted::Attempts(log.tally(), false));
        }
        let evidence = self.record_usage_evidence(&mut crate::run_engine::usage::Usage::default());
        let (reason, failure) = model_finish(self.finish.clone(), self.admission.failure().cloned())?;
        let sent = self.sent_usage();
        Ok(crate::run_engine::ModelEnd {
            finish: if interrupted { "aborted".into() } else { reason.kind },
            call: if interrupted {
                super::CallEnd::CLOSED
            } else {
                self.call_end()?
            },
            usage: sent.map(|_| Box::new(evidence.reported)),
            usage_fault: sent.and_then(crate::run_engine::usage::fault),
            streamed: self.usage.clone().map(Box::new),
            attempts: self.attempts.take(),
            authoritative: evidence.authoritative,
            failure,
            rejected: None,
        })
    }

    pub(in crate::run_engine) fn summary_batch(
        &mut self,
        batch: (Vec<StreamChunk>, Vec<usize>),
    ) -> Result<Option<ModelFailure>, Fault> {
        self.apply(batch, &mut Step::default(), false)?;
        self.admission.describe(ModelFailure::of_summary);
        Ok(self.admission.failure().cloned())
    }

    pub(in crate::run_engine) fn finish_summary(self) -> Result<(String, Option<UsageCounters>), Box<ModelFailure>> {
        let (finish, failure) = model_finish(self.finish, self.admission.into_failure())
            .map_err(|_| ModelFailure::invalid_chunk("invalid summary finish"))?;
        if let Some(failure) = failure {
            return Err(failure.into());
        }
        match summary_policy::ending(&finish.kind) {
            Ending::Rejected(message) => return Err(ModelFailure::summary_failure(message).into()),
            Ending::Failed => return Err(ModelFailure::summary_failure("compaction summarizer failed").into()),
            Ending::Answer => {}
        }
        if let Some(kind) = self.blocks.unfinished_extension() {
            let message = format!("cannot assemble incomplete block of type \"{kind}\"");
            return Err(ModelFailure::summary_failure(&message).into());
        }
        let assembled = self
            .blocks
            .finish(FinishMode::Complete, None)
            .map_err(|_| ModelFailure::invalid_chunk("invalid summary content"))?;
        let text = assembled
            .blocks
            .iter()
            .filter(|block| summary_policy::contributes(&block.kind))
            .filter_map(|block| block.fields.get("text").and_then(Value::as_str));
        Ok((
            summary_policy::summary(text).map_err(ModelFailure::summary_failure)?,
            self.usage,
        ))
    }
}
