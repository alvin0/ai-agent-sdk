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
    /// Identity used by the journal.
    pub id: String,
    /// Reason for the summary.
    pub trigger: CompactionTrigger,
    /// Estimated input tokens before replacing the prefix.
    pub estimated_tokens_before: u64,
    /// Estimated input tokens after replacement.
    pub estimated_tokens_after: u64,
    /// Pressure threshold, when a context window or input limit was known.
    pub threshold_tokens: Option<u64>,
    /// Estimated cost of the part of the input that cannot be shortened.
    pub estimated_non_compactable_tokens: u64,
    /// Reason the next pressure check was postponed, if any.
    pub backoff_reason: Option<crate::run_engine::CompactionBackoff>,
    /// Number of work steps to wait before checking pressure again.
    pub cooldown_steps: Option<u32>,
    /// Summary provider.
    pub provider: String,
    /// Model that produced this checkpoint.
    pub model: String,
    /// Sequence numbers shadowed by this checkpoint.
    pub shadowed_seqs: Vec<u32>,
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
    pub(super) session: &'a mut JsonSession,
    start: String,
    pub(super) cancel: Cancel,
    attempts: AttemptLog,
    pub(super) progress: Option<&'a mut super::foreground::Progress>,
}

fn empty_tools(tools: &[ToolDefinition]) -> bool {
    tools.is_empty()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Payload<'a> {
    provider: &'a str,
    model: &'a str,
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<&'a str>,
    #[serde(skip_serializing_if = "super::resident::empty_tools")]
    tools: &'a [ToolDefinition],
    tool_choice: &'static str,
    messages: &'a crate::run_engine::Messages,
}

fn main_context(window: u32, requested: Option<u32>) -> [f64; 2] {
    let window = f64::from(window);
    let Ok(reserve) = crate::model_limits::output_reserve(
        requested.map(f64::from),
        || Ok::<_, std::convert::Infallible>(None),
        || Ok((window, 0.0)),
        std::convert::identity,
    );
    [window, reserve]
}

impl Request {
    pub(super) fn payload_size(
        &self,
        model: &ModelRequest,
        messages: &crate::run_engine::Messages,
    ) -> Result<usize, WireFault> {
        crate::run_engine::wire::message_bytes(&Payload {
            provider: &self.provider,
            model: &self.model,
            max_tokens: model.max_tokens,
            reasoning_effort: model.reasoning_effort.as_deref(),
            system: self.system.as_deref().filter(|s| !s.is_empty()),
            tools: &self.tools,
            tool_choice: "none",
            messages,
        })
    }

    pub(super) fn resident(
        (id, stamp, trigger): (String, Stamp, CompactionTrigger),
        model: &mut ModelRequest,
        policy: &crate::run_engine::agent::Compaction,
        window: Option<u32>,
    ) -> Self {
        let Ok(window) =
            crate::model_limits::selected_window(window, || Ok::<_, std::convert::Infallible>(model.context_window));
        let context = window.map(|n| main_context(n, model.max_tokens));
        let summary_window = window.filter(|_| policy.summarization_model.is_none());
        if let Some(provider) = &policy.summarization_provider {
            model.provider.clone_from(provider);
        }
        if let Some(name) = &policy.summarization_model {
            model.model.clone_from(name);
        }
        let limit = super::selection::SummaryLimits::new(policy.max_summary_tokens, None, summary_window);
        model.max_tokens = Some(limit.maximum());
        model.reasoning_effort.clone_from(&policy.summarization_effort);
        model.limits.model_timeout = policy.summary_timeout;
        let mut summary_limits = ModelLimits::default();
        summary_limits.max_model_response_bytes = Some(policy.max_summary_response_bytes);
        summary_limits.max_model_stream_events = Some(policy.max_summary_stream_events);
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
            pins: Vec::new(),
            tools,
            trigger,
            provider: model.provider.clone(),
            model: model.model.clone(),
            generation: None,
            system: Some(model.system.to_string()),
            limits: Limits {
                context,
                max_input_tokens: policy.max_input_tokens.map(crate::run_engine::option_number),
                threshold_ratio: policy.threshold_ratio,
                retain_tokens: policy.retain_tokens.map(crate::run_engine::option_number),
                retain_ratio: policy.retain_ratio.unwrap_or(compaction_config::RETAIN_RATIO),
            },
            max_summary_input_chars: policy.max_summary_input_chars,
            max_summary_request_bytes: Some(policy.max_summary_request_bytes),
            max_summary_request_chars: policy.max_summary_request_chars,
            max_tool_result_chars: policy.max_tool_result_chars,
        }
    }
}

pub(super) struct Candidate {
    pub(super) request: Request,
    model: ModelRequest,
    estimate: super::plan_phase::Estimate,
}

impl JsonSession {
    pub(in crate::run_engine::session) fn manual_summary(
        &mut self,
        template: &RequestTemplate,
        id: String,
        stamp: Moment,
    ) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error> {
        self.check_admission()?;
        let start = stamp.at.clone();
        let Some((model, _)) = self.resident_summary(template, (id, stamp, CompactionTrigger::Manual))? else {
            return Ok(None);
        };
        self.manual_stream(model, start).map(Some)
    }

    pub(super) fn resident_summary(
        &mut self,
        template: &RequestTemplate,
        (id, stamp, trigger): (String, Moment, CompactionTrigger),
    ) -> Result<Option<(ModelRequest, crate::run_engine::protocol::Maintenance)>, Error> {
        let Some(candidate) = self.candidate(template, (id, stamp, trigger), None)? else {
            return Ok(None);
        };
        self.prepare_candidate(candidate, String::new())
    }

    pub(super) fn candidate(
        &mut self,
        template: &RequestTemplate,
        (id, stamp, trigger): (String, Moment, CompactionTrigger),
        standalone: Option<&[std::sync::Arc<crate::model::Message>]>,
    ) -> Result<Option<Candidate>, Error> {
        if !self.can_compact() {
            return Ok(None);
        }
        let mut model = template.request(ModelStage::Standard, Default::default(), Cancel::new());
        if standalone.is_some() {
            // No agent turn runs here, so the application owns the entire system prompt.
            model.system = template.definition.instructions.clone().into();
        }
        let Some(policy) = template.definition.compaction.as_ref() else {
            return Ok(None);
        };
        let mut request = Request::resident(
            (id, stamp.into(), trigger),
            &mut model,
            policy,
            template.definition.context_window,
        );
        request.pins = standalone.unwrap_or_default().to_vec();
        let estimate = self.request_estimate(&request)?;
        if !estimate.triggered(&request, self) {
            return Ok(None);
        }
        Ok(Some(Candidate {
            model,
            request,
            estimate,
        }))
    }

    pub(super) fn prepare_candidate(
        &mut self,
        candidate: Candidate,
        instructions: String,
    ) -> Result<Option<(ModelRequest, crate::run_engine::protocol::Maintenance)>, Error> {
        let Candidate {
            mut model,
            request,
            estimate,
        } = candidate;
        let Some((messages, notice)) = self.prepare_summary(request, estimate, |selected, request| {
            let messages = SummaryRequest::native(selected, request, instructions)?;
            let bytes = request.payload_size(&model, &messages)?;
            Ok((messages, bytes))
        })?
        else {
            return Ok(None);
        };
        model.messages = messages;
        model.output_format = Some(OutputFormat::Text);
        model.tool_choice = Some(ToolChoice::None);
        Ok(Some((model, notice)))
    }

    pub(super) fn manual_stream(
        &mut self,
        model: ModelRequest,
        start: String,
    ) -> Result<(ModelRequest, Summarizing<'_>), Error> {
        let pending = Summarizing {
            session: self,
            start,
            cancel: model.cancel.clone(),
            attempts: Default::default(),
            progress: None,
        };
        if let Some(work) = &pending.session.compaction
            && let Some(error) = work.request_error(work.request_bytes)?
        {
            return Err(Error::model(error.code, error.message));
        }
        Ok((model, pending))
    }
}

impl Summarizing<'_> {
    /// Attach this request's physical attempts before opening the provider stream.
    pub fn track_attempts(&mut self, request: &mut ModelRequest, clock: std::sync::Arc<dyn Clock>) {
        self.attempts = request.track_attempts(clock);
    }

    /// Accept a single chunk. The caller stops polling on a failed admission.
    pub fn push(&mut self, chunk: Chunk) -> Result<(), Error> {
        self.session.push_summary(Ok(chunk))
    }
}

impl JsonSession {
    pub(super) fn push_summary(&mut self, item: Result<Chunk, Error>) -> Result<(), Error> {
        let active = self
            .compaction
            .as_mut()
            .ok_or_else(|| Error::host("no pending summary"))?;
        active.summary.push_summary(item)
    }
}

impl super::Round {
    pub(super) fn push_summary(&mut self, item: Result<Chunk, Error>) -> Result<(), Error> {
        let Completion::Model { chunks, sizes, .. } = Completion::model_read(EffectId(0), Some(item))? else {
            return Err(Error::host("expected summary chunk"));
        };
        if let Some(error) = self.summary_batch((chunks, sizes)).map_err(WireFault::Run)? {
            return Err(Error::model(error.code, error.message));
        }
        Ok(())
    }
}

impl Summarizing<'_> {
    /// Finish the stream and atomically replace the selected prefix.
    pub fn commit(mut self, now: Moment) -> Result<Compacted, Error> {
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
            manual_bill,
            ..
        } = *active;
        let result = summary
            .finish_summary()
            .map_err(|error| Error::model(error.code, error.message))
            .and_then(|(summary, usage)| {
                let (reported, authoritative) = manual_bill.unwrap_or_else(|| {
                    let mut ledger = crate::run_engine::usage::Usage::default();
                    let bill = match self
                        .attempts
                        .transport(&attempt.id, &now.clone().into())
                        .and_then(|log| log.tally().settle(Vec::new(), usage.as_ref(), false))
                    {
                        Some(settled) => settled.charge(&mut ledger),
                        None => ledger.add(usage.as_ref()),
                    };
                    (Usage::from(&bill.reported), bill.authoritative)
                });
                let answer = Summary {
                    summary,
                    provider,
                    model,
                    usage: usage.map(Box::new),
                };
                let checkpoint = self
                    .session
                    .publish_compaction((attempt.id.clone(), plan, false), answer, &now.at)?;
                if let Some(progress) = self.progress.as_deref_mut() {
                    progress.committed(&attempt, &checkpoint);
                }
                Ok(checkpoint.report(reported, authoritative))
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
