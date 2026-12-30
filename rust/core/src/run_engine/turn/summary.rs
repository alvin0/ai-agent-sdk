//! Model summary projection for compaction.
use super::{Fault, FinishMode, Round, Step, model_reply::model_finish};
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
        match finish.kind.as_str() {
            "max-tokens" => {
                return Err(
                    ModelFailure::summary_failure("compaction summary was truncated at maxSummaryTokens").into(),
                );
            }
            "tool-calls" => {
                return Err(ModelFailure::summary_failure("compaction summarizer attempted a tool call").into());
            }
            "aborted" | "error" => return Err(ModelFailure::summary_failure("compaction summarizer failed").into()),
            _ => {}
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
            .filter(|block| block.kind == "text")
            .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        let summary =
            text.trim_matches(|ch: char| u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace));
        if summary.is_empty() {
            return Err(ModelFailure::summary_failure("compaction summarizer produced no text").into());
        }
        Ok((summary.to_owned(), self.usage))
    }
}
