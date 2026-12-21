//! Model summary projection for compaction.
use super::{Fault, FinishMode, Round, Step, model_reply::model_finish};
use crate::{
    model::{StreamChunk, UsageCounters},
    run_engine::ModelFailure,
};
use serde_json::Value;

impl Round {
    pub(in crate::run_engine) fn summary_batch(
        &mut self,
        batch: (Vec<StreamChunk>, Vec<usize>),
    ) -> Result<Option<ModelFailure>, Fault> {
        self.apply(batch, &mut Step::default(), false)?;
        Ok(self.admission.failure().cloned())
    }

    pub(in crate::run_engine) fn finish_summary(self) -> Result<(String, Option<UsageCounters>), ModelFailure> {
        let (finish, failure) = model_finish(self.finish, self.admission.into_failure())
            .map_err(|_| ModelFailure::invalid_chunk("invalid summary finish"))?;
        if let Some(failure) = failure {
            return Err(failure);
        }
        match finish.kind.as_str() {
            "max-tokens" | "length" => {
                return Err(ModelFailure::summary_failure(
                    "compaction summary was truncated at maxSummaryTokens",
                ));
            }
            "tool-calls" => {
                return Err(ModelFailure::summary_failure(
                    "compaction summarizer attempted a tool call",
                ));
            }
            "aborted" | "error" => return Err(ModelFailure::summary_failure("compaction summarizer failed")),
            _ => {}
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
            return Err(ModelFailure::summary_failure("compaction summarizer produced no text"));
        }
        Ok((summary.to_owned(), self.usage))
    }
}
