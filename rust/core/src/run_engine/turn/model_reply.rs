mod projection;
use super::{AssistantDraft, Round, emit_ends};
use crate::{
    model::{FinishReason, StreamChunk, UsageCounters},
    run_engine::{
        AgentRun, Effect, Fault, HistoryEvent, ModelEnd, ModelFailure, ModelStage, Phase, Reason, Step, ToolCall,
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
    sanitized: bool,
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
        let complete = round.admission.failure().is_none()
            && round
                .finish
                .as_ref()
                .is_none_or(|reason| matches!(reason.kind.as_str(), "stop" | "tool-calls"));
        round.finish_text(step, complete);
        let call = round.call_end();
        let (finish, failure) = model_finish(round.finish, round.admission.into_failure())?;
        let (mut finish, failure) = if finish.kind == "stop" && round.blocks.has_unfinished_extension() {
            (
                FinishReason::new("error"),
                Some(ModelFailure::invalid_chunk("unfinished content block")),
            )
        } else {
            (finish, failure)
        };
        let mode = match finish.kind.as_str() {
            "error" => FinishMode::Failed,
            "aborted" => FinishMode::Interrupted,
            "max-tokens" => FinishMode::Truncated,
            _ => FinishMode::Complete,
        };
        let mut assembled = round.blocks.finish(mode, round.replay)?;
        let mut calls = Round::calls(&assembled.blocks)?;
        if self.model_stage == ModelStage::ForcedFinal
            && !calls.is_empty()
            && matches!(finish.kind.as_str(), "stop" | "tool-calls")
        {
            assembled.label_forced_text();
            discard_tool_calls(&mut assembled);
            calls.clear();
            finish.kind = "stop".into();
        }
        if self.model_stage == ModelStage::Process {
            assembled.label_process_text();
        } else {
            assembled.label_text(matches!(mode, FinishMode::Complete) && !calls.is_empty());
        }
        step.model = Some(ModelEnd {
            finish: finish.kind.clone(),
            usage: round.usage.is_some().then(|| Box::new(evidence.reported)),
            authoritative: evidence.authoritative,
            failure: failure.clone(),
            call,
        });
        let (exact, trimmed, text) = self.answer_projection(&mut assembled, (mode, &finish.kind), calls.is_empty());
        let prepared = PreparedReply {
            exact,
            sanitized: trimmed,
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

    fn answer_projection(
        &self,
        assembled: &mut Assembly,
        (mode, finish): (FinishMode, &str),
        no_calls: bool,
    ) -> (bool, bool, Option<Projection>) {
        use crate::run_engine::deep::marker;
        let partial = !matches!(mode, FinishMode::Complete) && marker::prefix(&assembled.blocks);
        let exact = self.validation_stage() != ModelStage::Final
            && no_calls
            && (finish == "stop" && marker::exact(&assembled.blocks)
                || partial && matches!(mode, FinishMode::Truncated) && self.deep.is_some()
                || matches!(mode, FinishMode::Interrupted) && self.keep_interrupted_draft(&assembled.blocks));
        if partial && !exact {
            assembled.blocks.retain(|block| block.kind != "text");
        }
        let trimmed = !exact && marker::strip(&mut assembled.blocks);
        let text = Round::message_text(&assembled.blocks).map(|text| {
            if trimmed {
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
        (exact, trimmed, text)
    }

    fn validate_prepared_reply(&mut self, step: &mut Step, mut prepared: PreparedReply) -> Result<(), Fault> {
        let policy_open = !self.usage_required && self.token_stop.is_none();
        let validates = policy_open && self.validation_stage().validates(&prepared.finish);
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

    fn publish_prepared_reply(&mut self, step: &mut Step, prepared: PreparedReply, valid: bool) -> Result<(), Fault> {
        let PreparedReply {
            assembly: mut assembled,
            exact,
            sanitized,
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
            self.retries.recovered();
            self.emit_step_end(step);
            let interrupted = finish == "aborted";
            let draft = AssistantDraft {
                assembly: assembled,
                usage,
                interrupted,
                sanitized: false,
            };
            self.publish_deep_marker(step, draft)?;
            return self.finish_model(step, &finish, calls);
        }
        if policy_open && let Some(failure) = self.validation_stage().failure(!calls.is_empty(), valid) {
            discard_tool_calls(&mut assembled);
            return self.review_request_error(step, failure, (assembled, usage));
        }
        if finish == "error" {
            return self.review_request_error(step, failure.ok_or(Fault::InvalidModelOutput)?, (assembled, usage));
        }
        let indexes = std::mem::take(&mut assembled.indexes);
        let duplicate_ids = std::mem::take(&mut assembled.duplicate_ids);
        let interrupted = finish == "aborted";
        let message = (!assembled.blocks.is_empty()).then(|| {
            let draft = AssistantDraft {
                assembly: assembled,
                usage,
                interrupted,
                sanitized,
            };
            self.record_assistant(step, draft)
        });
        let answer = (text, finish == "stop" || sanitized);
        self.project_answer(step, answer, (&indexes, message.as_ref(), mode))?;
        self.retries.recovered();
        if calls.is_empty() {
            self.emit_step_end(step);
        }
        if let Some(message) = message {
            self.emit_assistant(step, message);
        }
        self.warn_duplicate_calls(step, &duplicate_ids);
        self.finish_model(step, &finish, calls)
    }

    fn warn_duplicate_calls(&mut self, step: &mut Step, ids: &[String]) {
        if !ids.is_empty() {
            let notice = crate::agent_loop::round::duplicate_call_notice(ids.iter().map(String::as_str));
            self.append_advice(step, "tool-loop-duplicate-guard", &notice);
        }
    }

    fn finish_model(&mut self, step: &mut Step, finish: &str, calls: Vec<ToolCall>) -> Result<(), Fault> {
        self.apply_deep_steering()?;
        if self.usage_required && finish != "aborted" {
            return self.stop_for_usage(step, calls);
        }
        use super::super::token_budget::Stop;
        let stops_here = match &self.token_stop {
            Some(Stop::Unavailable { .. }) => calls.is_empty(),
            Some(Stop::Exhausted) => !calls.is_empty() || self.model_stage == ModelStage::Process,
            None => false,
        };
        if finish != "aborted"
            && stops_here
            && let Some(stop) = self.token_stop.take()
        {
            return self.stop_for_token_ceiling(step, calls, stop);
        }
        let tool_surface = match self.tool_surface {
            super::super::ToolSurface::Direct => true,
            super::super::ToolSurface::Catalog { native } | super::super::ToolSurface::Disabled { native } => {
                native || !self.tool_catalog.is_empty()
            }
        };
        match finish {
            "tool-calls" if !tool_surface => {
                self.history_needs_pairing |= !calls.is_empty();
                self.consider_terminal(step, Reason::Completed)
            }
            "stop" if self.model_stage == ModelStage::ForcedFinal && calls.is_empty() => {
                self.finish_budget_answer(step)
            }
            "tool-calls" if !calls.is_empty() && self.config.use_tool_scheduler => self.schedule_tools(step, calls),
            "tool-calls" if !calls.is_empty() => {
                self.phase = Phase::Tools(calls);
                self.issue_tools(step)
            }
            "stop" if calls.is_empty() && self.continue_for_steering(step) => self.next_model(step),
            "stop" if calls.is_empty() && self.model_stage == ModelStage::Process => {
                self.finish_structured_process(step)
            }
            "stop" if calls.is_empty() => self.consider_terminal(step, Reason::Completed),
            "max-tokens" | "length" if calls.is_empty() => self.consider_terminal(step, Reason::MaxTokens),
            "aborted" => {
                self.record_interruption(step);
                self.consider_terminal(step, Reason::Aborted)
            }
            _ => Err(Fault::InvalidModelOutput),
        }
    }
    fn continue_for_steering(&self, step: &Step) -> bool {
        self.injected.extending()
            && !self.step_budget_spent()
            && self.token_stop.is_none()
            && (!self.config.hooks.terminal_recovery
                || !crate::provider_http::policy::js_trim(&self.text).is_empty()
                || step.history.iter().any(|row| {
                    matches!(row, HistoryEvent::Assistant { message, .. }
                        if super::super::model_output::has_image(message))
                }))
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
