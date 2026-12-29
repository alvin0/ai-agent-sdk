//! Native summary requests use the same selected surface, replay, admission and journal
//! as the wire request. The mutable session borrow lasts until the provider settles.
use super::{
    CompactionTrigger, Completion, JsonSession, Limits, ModelLimits, Request, Stamp, Summary, SummaryRequest, WireFault,
};
use crate::{
    compaction_config,
    model::ToolDefinition,
    run_engine::{
        EffectId, ModelStage,
        agent::{
            AttemptLog, Cancel, Chunk, Clock, Error, ModelRequest, Moment, OutputFormat, RequestTemplate, ToolChoice,
            Usage,
        },
    },
};
use serde_json::Value;

/// A successful checkpoint in the session journal.
pub struct Compacted {
    /// Summary text included in later requests.
    pub summary: String,
    /// Number of original journal messages shadowed by the checkpoint.
    pub replaced: usize,
    /// Billed counters across the summary provider's physical attempts.
    pub usage: Usage,
    /// Whether every attempt returned complete usage.
    pub authoritative: bool,
}

/// A summary stream waiting for provider chunks.
pub struct Summarizing<'a> {
    session: &'a mut JsonSession,
    start: String,
    cancel: Cancel,
    attempts: AttemptLog,
}

impl Request {
    fn manual(id: String, stamp: Stamp, model: &ModelRequest) -> Self {
        let mut summary_limits = ModelLimits::default();
        summary_limits.max_model_response_bytes = Some(u64::from(compaction_config::SUMMARY_RESPONSE_BYTES));
        summary_limits.max_model_stream_events = Some(u64::from(compaction_config::SUMMARY_EVENTS));
        let tools = model
            .tools
            .iter()
            .map(|tool| ToolDefinition {
                name: tool.name.clone(),
                fields: crate::model::ExtraFields::from_iter([
                    ("parameters".into(), tool.parameters.clone()),
                    ("description".into(), Value::String(tool.description.clone())),
                ]),
            })
            .collect();
        Self {
            id,
            stamp,
            summary_limits,
            tools,
            trigger: CompactionTrigger::Manual,
            provider: model.provider.clone(),
            model: model.model.clone(),
            generation: None,
            system: Some(model.system.to_string()),
            limits: Limits {
                context: None,
                max_input_tokens: None,
                threshold_ratio: compaction_config::THRESHOLD_RATIO,
                retain_tokens: None,
                retain_ratio: compaction_config::RETAIN_RATIO,
            },
            max_summary_input_chars: compaction_config::SUMMARY_INPUT_CHARS,
            max_summary_request_bytes: Some(u64::from(compaction_config::SUMMARY_REQUEST_BYTES)),
            max_summary_request_chars: compaction_config::SUMMARY_REQUEST_CHARS,
            max_tool_result_chars: compaction_config::TOOL_RESULT_CHARS,
        }
    }
}

impl JsonSession {
    pub(in crate::run_engine::session) fn manual_summary(
        &mut self,
        template: &RequestTemplate,
        id: String,
        stamp: Moment,
    ) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error> {
        self.check_admission()?;
        if !self.can_compact() {
            return Ok(None);
        }
        let mut model = template.request(ModelStage::Standard, Default::default(), Cancel::new());
        let request = Request::manual(id, stamp.into(), &model);
        let estimate = self.request_estimate(&request)?;
        let start = request.stamp.at.clone();
        let Some((messages, _)) = self.prepare_summary(request, estimate, |selected, request| {
            let messages = SummaryRequest::native(selected, request)?;
            let bytes = crate::run_engine::wire::message_bytes(&messages)?;
            Ok((messages, bytes))
        })?
        else {
            return Ok(None);
        };
        model.messages = messages;
        model.output_format = Some(OutputFormat::Text);
        model.tool_choice = Some(ToolChoice::None);
        let pending = Summarizing {
            session: self,
            start,
            cancel: model.cancel.clone(),
            attempts: Default::default(),
        };
        if let Some(work) = &pending.session.compaction
            && work
                .request_limit
                .is_some_and(|limit| u64::try_from(work.request_bytes).is_ok_and(|n| n > limit))
        {
            return Err(Error::host("compaction request exceeds the summary byte limit"));
        }
        Ok(Some((model, pending)))
    }
}

impl Summarizing<'_> {
    /// Attach this request's physical attempts before opening the provider stream.
    pub fn track_attempts(&mut self, request: &mut ModelRequest, clock: std::sync::Arc<dyn Clock>) {
        self.attempts = request.track_attempts(clock);
    }

    /// Accept a single chunk. The caller stops polling on a failed admission.
    pub fn push(&mut self, chunk: Chunk) -> Result<(), Error> {
        let Completion::Model { chunks, sizes, .. } = Completion::model_read(EffectId(0), Some(Ok(chunk)))? else {
            return Err(Error::host("expected summary chunk"));
        };
        let active = self
            .session
            .compaction
            .as_mut()
            .ok_or_else(|| Error::host("no pending summary"))?;
        if let Some(error) = active.summary.summary_batch((chunks, sizes)).map_err(WireFault::Run)? {
            return Err(Error::model(error.code, error.message));
        }
        Ok(())
    }

    /// Finish the stream and atomically replace the selected prefix.
    pub fn commit(self, now: Moment) -> Result<Compacted, Error> {
        let active = self
            .session
            .compaction
            .take()
            .ok_or_else(|| Error::host("no pending summary"))?;
        let super::ActiveCompaction {
            attempt,
            plan,
            summary,
            provider,
            model,
            ..
        } = *active;
        let result = summary
            .finish_summary()
            .map_err(|error| Error::model(error.code, error.message))
            .and_then(|(summary, usage)| {
                let mut ledger = crate::run_engine::usage::Usage::default();
                let bill = match self
                    .attempts
                    .transport(&attempt.id, &now.clone().into())
                    .and_then(|log| log.tally().settle(Vec::new(), usage.as_ref(), false))
                {
                    Some(settled) => settled.charge(&mut ledger),
                    None => ledger.add(usage.as_ref()),
                };
                let answer = Summary {
                    summary,
                    provider,
                    model,
                    usage: usage.map(Box::new),
                };
                let checkpoint = self
                    .session
                    .publish_compaction((attempt.id.clone(), plan), answer, &now.at)?;
                Ok(Compacted {
                    summary: checkpoint.summary,
                    usage: Usage::from(&bill.reported),
                    authoritative: bill.authoritative,
                    replaced: checkpoint.shadowed_seqs.len(),
                })
            });
        if let Err(error) = &result {
            self.session.compaction_failed(attempt.id, now.at, error.to_string())?;
        }
        result
    }
}

impl Drop for Summarizing<'_> {
    fn drop(&mut self) {
        if self.session.compaction.is_some() {
            let reason = "compaction stream interrupted";
            self.cancel.cancel(reason);
            let _ = self.session.abort_maintenance(&self.start, reason);
        }
    }
}
