mod finish;
mod projection;
use super::{AssistantDraft, Round, emit_ends};
use crate::{
    model::{FinishReason, StreamChunk, UsageCounters},
    run_engine::{
        AgentRun, Effect, Fault, ModelEnd, ModelFailure, ModelStage, Phase, Reason, Step, ToolCall,
        deep::marker::{self, Stripped},
        model_assembly::{Assembly, FinishMode},
    },
};

#[derive(serde::Deserialize)]
#[serde(tag = "status", rename_all = "camelCase", deny_unknown_fields)]
pub enum ModelClose {
    Closed,
    TeardownTimedOut { milliseconds: f64 },
}

pub(in crate::run_engine) struct PreparedReply {
    assembly: Assembly,
    exact: bool,
    marker: Stripped,
    calls: Vec<ToolCall>,
    failure: Option<ModelFailure>,
    finish: String,
    mode: FinishMode,
    text: Option<Projection>,
    usage: Option<UsageCounters>,
    end: Option<ModelEnd>,
}

enum Projection {
    Block(usize),
    Joined(String),
}

impl PreparedReply {
    fn projected_text(&self) -> &str {
        match self.text.as_ref() {
            Some(Projection::Block(index)) => self
                .assembly
                .blocks
                .get(*index)
                .and_then(|block| block.fields.get("text")?.as_str())
                .unwrap_or_default(),
            Some(Projection::Joined(text)) => text,
            None => "",
        }
    }
}

/// The end of a reply, and how its blocks close. An extension block without an end breaks the reply.
fn settle_finish(
    unfinished: Option<&str>,
    (finish, failure): (FinishReason, Option<ModelFailure>),
) -> ((FinishReason, Option<ModelFailure>), [FinishMode; 2]) {
    let mode = match finish.kind.as_str() {
        "error" => FinishMode::Failed,
        "aborted" => FinishMode::Interrupted,
        "max-tokens" => FinishMode::Truncated,
        _ => FinishMode::Complete,
    };
    match unfinished.filter(|_| finish.kind != "aborted") {
        // A broken block must not discard the text that the user already has.
        Some(kind) => (
            (FinishReason::new("error"), Some(ModelFailure::unfinished_block(kind))),
            [FinishMode::Failed, FinishMode::Interrupted],
        ),
        None => ((finish, failure), [mode, mode]),
    }
}

impl AgentRun {
    pub(in crate::run_engine) fn model(
        &mut self,
        step: &mut Step,
        batch: (Vec<StreamChunk>, Vec<usize>),
        (eof, wait): (bool, Option<super::ReadReceipt>),
    ) -> Result<(), Fault> {
        let Phase::Model(round) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        round.apply(batch, step, self.config.emit_events)?;
        if !eof {
            if round.admission.failure().is_none() {
                round.accept_read_wait(wait, step)?;
            }
            let failure = round.admission.failure().cloned();
            let id = self.next_id()?;
            let effect = failure.map_or(Effect::Pull { id }, |failure| Effect::CloseModel {
                id,
                abort_message: failure.stream_abort_message().to_owned(),
                failure,
            });
            step.effects.push(effect);
            return Ok(());
        }
        let round = std::mem::take(round.as_mut());
        self.assemble_model(step, round)
    }

    pub(in crate::run_engine) fn model_closed(&mut self, step: &mut Step, close: ModelClose) -> Result<(), Fault> {
        let Phase::Model(round) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        if let ModelClose::TeardownTimedOut { milliseconds } = close {
            if !milliseconds.is_finite() || milliseconds <= 0.0 {
                return Err(Fault::CompletionKind);
            }
            let limit = ryu_js::Buffer::new().format(milliseconds).to_owned();
            round.admission.replace_with_teardown_error(limit);
        }
        let round = std::mem::take(round.as_mut());
        self.assemble_model(step, round)
    }

    fn assemble_model(&mut self, step: &mut Step, mut round: Round) -> Result<(), Fault> {
        let evidence = round.record_usage_evidence(&mut self.usage);
        self.charge_stream(&evidence);
        let complete = round.admission.failure().is_none()
            && round
                .finish
                .as_ref()
                .is_none_or(|reason| !matches!(reason.kind.as_str(), "error" | "aborted" | "max-tokens"));
        let tail = round.take_tail(complete);
        let call = round.call_end()?;
        let sent = round.sent_usage();
        let (sent_usage, usage_fault) = (sent.is_some(), sent.and_then(crate::run_engine::usage::fault));
        let (finish, failure) = model_finish(round.finish, round.admission.into_failure())?;
        let ((mut finish, failure), [mode, kept]) =
            settle_finish(round.blocks.unfinished_extension(), (finish, failure));
        let mut assembled = round.blocks.finish_after(kept, round.replay, |id| self.used_call(id))?;
        if matches!(mode, FinishMode::Failed) && !assembled.usable_calls() {
            discard_tool_calls(&mut assembled);
        }
        let mut calls = Round::calls(&assembled.blocks)?;
        let provider_finish = finish.kind.clone();
        if !calls.is_empty() && self.drops_disabled_calls(&mut assembled, &mut finish) {
            discard_tool_calls(&mut assembled);
            calls.clear();
        }
        if self.model_stage == ModelStage::Process {
            assembled.label_process_text();
        } else {
            let called = !calls.is_empty() || !assembled.duplicate_ids.is_empty();
            assembled.label_text(matches!(mode, FinishMode::Complete) && called);
        }
        if let Some((index, text)) = tail {
            let phase = assembled.text_phase(index);
            step.events
                .push(crate::run_engine::Event::TextDelta { index, text, phase });
        }
        step.model = Some(ModelEnd {
            finish: provider_finish,
            usage: sent_usage.then(|| Box::new(evidence.reported)),
            streamed: round.usage.clone().map(Box::new),
            usage_fault,
            rejected: None,
            authoritative: evidence.authoritative,
            failure: failure.clone(),
            call,
        });
        let (exact, marker, text) = self.answer_projection(&mut assembled, (mode, &finish.kind), calls.is_empty());
        let prepared = PreparedReply {
            exact,
            marker,
            assembly: assembled,
            calls,
            failure,
            finish: finish.kind,
            mode,
            text,
            usage: round.usage,
            end: None,
        };
        self.validate_prepared_reply(step, prepared)
    }

    /// A reply that cannot call tools keeps no call when it answers or when it failed. Any other
    /// reply with a call is invalid.
    fn drops_disabled_calls(&self, assembled: &mut Assembly, finish: &mut FinishReason) -> bool {
        let forced = self.model_stage == ModelStage::ForcedFinal;
        match finish.kind.as_str() {
            "stop" | "tool-calls" if forced && assembled.label_forced_answer() => {
                finish.kind = "stop".into();
                true
            }
            "error" => forced || self.model_stage == ModelStage::Final,
            _ => false,
        }
    }

    fn answer_projection(
        &self,
        assembled: &mut Assembly,
        (mode, finish): (FinishMode, &str),
        no_calls: bool,
    ) -> (bool, Stripped, Option<Projection>) {
        // A plain turn has no deep answer. It takes the marker only out of a reply with calls.
        let literal = self.opened.surface.shows_literal_text();
        let partial = !literal && !matches!(mode, FinishMode::Complete) && marker::prefix(&assembled.blocks);
        let exact = !literal
            && self.validation_stage() != ModelStage::Final
            && no_calls
            && (finish == "stop" && marker::exact(&assembled.blocks)
                || partial && matches!(mode, FinishMode::Truncated) && self.deep.is_some()
                || matches!(mode, FinishMode::Interrupted) && self.keep_interrupted_draft(&assembled.blocks));
        if partial && !exact {
            assembled.blocks.retain(|block| block.kind != "text");
        }
        let stripped = if exact || literal && no_calls {
            Stripped::Nothing
        } else {
            marker::strip(&mut assembled.blocks)
        };
        let text = Round::message_text(&assembled.blocks).map(|text| {
            if stripped != Stripped::Nothing && !literal {
                return Projection::Joined(crate::provider_http::policy::js_trim(&text).to_owned());
            }
            if let std::borrow::Cow::Borrowed(value) = text
                && let Some(index) = assembled.blocks.iter().position(|block| {
                    block
                        .fields
                        .get("text")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| std::ptr::eq(s, value))
                })
            {
                return Projection::Block(index);
            }
            Projection::Joined(text.into_owned())
        });
        (exact, stripped, text)
    }

    fn validate_prepared_reply(&mut self, step: &mut Step, mut prepared: PreparedReply) -> Result<(), Fault> {
        let validates = self.validation_stage().validates(&prepared.finish);
        if validates && self.validate_output {
            let id = self.next_id()?;
            let text = prepared.projected_text().to_owned();
            step.unvalidated = true;
            prepared.end.clone_from(&step.model);
            self.phase = Phase::ValidateOutput(Box::new(prepared));
            step.effects.push(Effect::ValidateOutput { id, text });
            return Ok(());
        }
        let valid = !validates || ModelStage::valid_json(prepared.projected_text());
        self.publish_prepared_reply(step, prepared, valid)
    }

    fn validation_stage(&self) -> ModelStage {
        if self.model_stage == ModelStage::ForcedFinal && self.config.structured_output {
            ModelStage::Final
        } else {
            self.model_stage
        }
    }

    pub(in crate::run_engine) fn output_validated(&mut self, step: &mut Step, valid: bool) -> Result<(), Fault> {
        let Phase::ValidateOutput(mut prepared) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        step.model = prepared.end.take();
        self.publish_prepared_reply(step, *prepared, valid)
    }

    fn publish_exact_reply(
        &mut self,
        step: &mut Step,
        (assembly, usage): (Assembly, Option<UsageCounters>),
        (finish, calls): (String, Vec<ToolCall>),
    ) -> Result<(), Fault> {
        self.retries.recovered();
        self.emit_step_end(step);
        let draft = AssistantDraft {
            assembly,
            usage,
            interrupted: finish == "aborted",
            sanitized: false,
        };
        self.publish_deep_marker(step, draft)?;
        self.leave_reply(step, finish, calls)
    }

    fn emit_reply(
        &mut self,
        step: &mut Step,
        message: std::sync::Arc<crate::model::Message>,
        (finish, marker): (&str, Stripped),
    ) {
        if self.repeats_empty_answer(finish) {
            self.recent_tool_results.clear();
            step.reply = Some(message);
        } else if marker == Stripped::Nothing {
            self.emit_assistant(step, message);
        } else {
            self.announce_assistant(step, message);
        }
    }

    fn publish_prepared_reply(&mut self, step: &mut Step, prepared: PreparedReply, valid: bool) -> Result<(), Fault> {
        let blank = crate::provider_http::policy::js_trim(prepared.projected_text()).is_empty();
        let PreparedReply {
            assembly: mut assembled,
            exact,
            marker,
            calls,
            failure,
            finish,
            mode,
            text,
            usage,
            end: _,
        } = prepared;
        let policy_open = !self.usage_required && self.token_stop.is_none();
        if policy_open && exact {
            return self.publish_exact_reply(step, (assembled, usage), (finish, calls));
        }
        if !matches!(finish.as_str(), "error" | "aborted")
            && let Some(failure) = self
                .validation_stage()
                .failure(!calls.is_empty(), valid)
                .or_else(|| (!assembled.usable_calls()).then(ModelFailure::unusable_call))
        {
            if let Some(end) = &mut step.model {
                end.rejected = Some(failure.clone());
            }
            discard_tool_calls(&mut assembled);
            return self.review_request_error(step, failure, (assembled, usage));
        }
        if finish == "error" {
            return self.review_request_error(step, failure.ok_or(Fault::InvalidModelOutput)?, (assembled, usage));
        }
        let indexes = std::mem::take(&mut assembled.indexes);
        let duplicate_ids = std::mem::take(&mut assembled.duplicate_ids);
        let interrupted = finish == "aborted" && !self.answers_only();
        let message = (!assembled.blocks.is_empty()).then(|| {
            let draft = AssistantDraft {
                assembly: assembled,
                usage,
                interrupted,
                sanitized: marker == Stripped::Leading,
            };
            self.record_assistant(step, draft)
        });
        // An interrupted reply without an answer leaves the earlier answer. Any other
        // reply replaces it, also with nothing.
        let text = text.filter(|_| finish != "aborted" || !blank);
        let clear = finish == "stop" || (message.is_some() && finish != "aborted");
        let answer = (text, clear || marker != Stripped::Nothing);
        self.project_answer(step, answer, (&indexes, message.as_ref(), mode))?;
        self.retries.recovered();
        if calls.is_empty() {
            self.emit_step_end(step);
        }
        if let Some(message) = message {
            self.emit_reply(step, message, (&finish, marker));
        }
        if self.goes_on_after(&finish, calls.is_empty()) {
            self.warn_duplicate_calls(step, &duplicate_ids);
        }
        self.leave_reply(step, finish, calls)
    }
}

pub(super) fn model_finish(
    finish: Option<FinishReason>,
    rejected: Option<ModelFailure>,
) -> Result<(FinishReason, Option<ModelFailure>), Fault> {
    if rejected.is_some() {
        return Ok((FinishReason::new("error"), rejected));
    }
    let mut finish = finish.unwrap_or_else(|| FinishReason::new("stop"));
    let failure = if finish.kind == "error" || finish.kind == "aborted" {
        finish
            .fields
            .remove("failure")
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| Fault::InvalidModelOutput)?
    } else {
        None
    };
    Ok((finish, failure))
}

fn discard_tool_calls(assembled: &mut Assembly) {
    for index in (0..assembled.blocks.len()).rev() {
        if assembled
            .blocks
            .get(index)
            .is_some_and(|block| block.kind == "tool-call")
        {
            assembled.blocks.remove(index);
            assembled.indexes.remove(index);
        }
    }
}
