mod admission;
mod chunk;
pub(super) use chunk::decode_chunk;
mod model_read;
mod model_reply;
mod model_timers;
mod round;
mod summary;
mod tail;
mod usage_guard;
mod validation;

pub(super) use admission::Limits as ModelLimits;
pub use model_read::ReadReceipt;
pub use model_reply::ModelClose;
pub(super) use model_reply::PreparedReply;

use super::model_assembly::{Assembly, FinishMode};
use super::{
    AgentRun, CallEnd, Completion, Effect, Event, Fault, HistoryEvent, ModelEnd, ModelStage, Pending, Phase, Reason,
    Step, TextPhase, ToolCall,
};
use crate::model::{ContentBlock, ExtraFields, Message, UsageCounters};
use round::Accounted;
pub(super) use round::Round;
use serde_json::{Value, json};
use std::sync::Arc;
pub(super) use tail::StreamTail;

pub(super) struct AssistantDraft {
    pub(super) assembly: Assembly,
    pub(super) usage: Option<UsageCounters>,
    pub(super) interrupted: bool,
    pub(super) sanitized: bool,
}

impl AgentRun {
    pub(super) fn retain_provider_accounting(
        &mut self,
        report: Option<&super::report::ModelRecord>,
        transport: Option<&super::report::transport::Transport>,
    ) {
        let Phase::Model(round) = &mut self.phase else {
            return;
        };
        if let Some(report) = report {
            round.accounted_usage = Some(Accounted::Report(
                Box::new(report.reported.clone()),
                report.authoritative,
            ));
        } else if let Some(transport) = transport {
            round.accounted_usage = Some(Accounted::Attempts(transport.tally()));
        }
    }

    pub(super) fn retain_model_batch(
        &mut self,
        step: &mut Step,
        batch: (Vec<crate::model::StreamChunk>, Vec<usize>),
    ) -> Result<(), Fault> {
        let Phase::Model(round) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        round.apply(batch, step, self.config.emit_events)
    }

    pub(super) fn retain_interrupted_model(&mut self, step: &mut Step, model_started: bool) -> Result<(), Fault> {
        let Phase::Model(round) = &mut self.phase else {
            return Ok(());
        };
        let mut round = *std::mem::take(round);
        if model_started {
            let evidence = round.record_usage_evidence(&mut self.usage);
            step.model = Some(ModelEnd {
                finish: "aborted".into(),
                authoritative: evidence.authoritative,
                usage: round.usage.is_some().then(|| Box::new(evidence.reported)),
                failure: None,
                call: CallEnd::CLOSED,
            });
        }
        let Round { blocks, usage, .. } = round;
        let mut assembled = blocks.finish(FinishMode::Interrupted, None)?;
        if self.model_stage == ModelStage::Process {
            assembled.label_process_text();
        } else {
            assembled.label_text(false);
        }
        if self.keep_interrupted_draft(&assembled.blocks) {
            self.emit_step_end(step);
            return self.publish_deep_marker(
                step,
                AssistantDraft {
                    assembly: assembled,
                    usage,
                    interrupted: true,
                    sanitized: false,
                },
            );
        }
        if let Some(text) = Round::message_text(&assembled.blocks) {
            self.text = text.into_owned().into();
        }
        if self.config.emit_events {
            text_ends(step, &assembled, true);
            self.emit_step_end(step);
        }
        if !assembled.blocks.is_empty() {
            self.history_needs_pairing |= assembled.blocks.iter().any(|block| block.kind == "tool-call");
            self.publish_assistant(
                step,
                AssistantDraft {
                    assembly: assembled,
                    usage,
                    interrupted: true,
                    sanitized: false,
                },
            );
        }
        Ok(())
    }

    pub(super) fn record_interruption(&mut self, step: &mut Step) {
        let text = concat!(
            "The previous request was interrupted before it finished. ",
            "Use the next message to determine what to do next."
        );
        let message = self.message(
            "user",
            vec![ContentBlock {
                kind: "text".into(),
                fields: ExtraFields::from_iter([("text".into(), json!(text))]),
            }],
            json!({ "kind": "app", "producer": "turn-interrupted" }),
        );
        step.history.push(HistoryEvent::User {
            message: message.clone(),
        });
        self.history.push(message);
    }

    pub(super) fn publish_assistant(&mut self, step: &mut Step, draft: AssistantDraft) {
        let message = self.record_assistant(step, draft);
        self.emit_assistant(step, message);
    }

    pub(super) fn record_assistant(&mut self, step: &mut Step, draft: AssistantDraft) -> Arc<Message> {
        let AssistantDraft {
            assembly: Assembly { blocks, replay, .. },
            usage,
            interrupted,
            sanitized,
        } = draft;
        let mut source = ExtraFields::from_iter([
            ("kind".into(), json!("model")),
            ("provider".into(), json!(self.config.provider)),
            ("model".into(), json!(self.config.model)),
        ]);
        if let Some(replay) = replay {
            source.insert("replayState".into(), replay);
        }
        let source = if sanitized {
            json!({"kind":"app", "producer":"deep-mode-kept-answer"})
        } else {
            Value::Object(source)
        };
        let message = self.message("assistant", blocks, source);
        // Keep one immutable body for the journal, public event and terminal response.
        self.history.push(message.clone());
        step.history.push(HistoryEvent::Assistant {
            message: message.clone(),
            usage: usage.map(Box::new),
            interrupted: interrupted.then_some(true),
            omitted_images: None,
        });
        message
    }

    pub(super) fn emit_assistant(&mut self, step: &mut Step, message: Arc<Message>) {
        if self.config.emit_events {
            let content = super::assistant_events::render(&message, &self.recent_tool_results);
            step.events.push(Event::AssistantMessage { message });
            step.events.extend(content);
            self.recent_tool_results.clear();
        }
    }

    pub(super) fn tools(&mut self, step: &mut Step, completions: Vec<Completion>) -> Result<(), Fault> {
        for (effect, reply) in std::mem::take(&mut self.pending).into_iter().zip(completions) {
            let (Pending::Tool(_, call), Completion::Tool { result, .. }) = (effect, reply) else {
                return Err(Fault::CompletionKind);
            };
            let disposition = (result.admitted, result.budget_declined);
            let result = result.project(self.config.legacy_tool_errors)?;
            let result = self.bound_tool_output(&call.tool_name, result)?;
            if !result.is_error && result.concludes_turn == Some(true) {
                self.tool_conclusion.get_or_insert_with(|| call.tool_name.clone());
            }
            self.publish_tool_result(step, call, (result, disposition))?;
        }
        self.issue_tools(step)
    }

    pub(super) fn publish_tool_result(
        &mut self,
        step: &mut Step,
        call: ToolCall,
        (result, (admitted, declined)): (super::ToolResult, (bool, bool)),
    ) -> Result<(), Fault> {
        if let Some(error) = &result.error {
            error.check_text()?;
        }
        if admitted {
            let status = match &result.error {
                Some(error) if error.code == "TOOL_ABORTED" => super::report::Status::Aborted,
                Some(_) => super::report::Status::Error,
                None => super::report::Status::Success,
            };
            self.tool_operations.record(status);
            step.pending_tool_successes += u64::from(status == super::report::Status::Success);
        }
        self.context_touch(&call, result.is_error);
        let additional_context = result.additional_context.clone();
        let result = Arc::new(result);
        let block = ContentBlock {
            kind: "tool-result".into(),
            fields: ExtraFields::from_iter([
                ("toolCallId".into(), json!(call.call_id)),
                ("content".into(), json!(result.content)),
                ("isError".into(), json!(result.is_error)),
            ]),
        };
        let message = self.message("user", vec![block], json!({"kind": "tool", "callId": call.call_id}));
        if self.config.emit_events {
            self.recent_tool_results.push(call.call_id.clone());
            step.events.push(Event::ToolResult {
                call: call.clone(),
                result: result.clone(),
                dispatched: (!admitted).then_some(false),
                declined: declined.then_some(true),
            });
        }
        step.history.push(HistoryEvent::ToolResult {
            call_id: call.call_id,
            message: message.clone(),
            result,
        });
        self.history.push(message);
        if !additional_context.is_empty() {
            let source = json!({"kind": "app", "producer": format!("tool:{}", call.tool_name)});
            let message = self.message("user", additional_context, source);
            step.history.push(HistoryEvent::User {
                message: message.clone(),
            });
            self.history.push(message);
        }
        let budgeted = self
            .tool_catalog
            .get(&call.tool_name)
            .is_none_or(|tool| tool.control.is_some() || !tool.budget_exempt);
        if admitted && budgeted {
            self.tool_calls = self.tool_calls.checked_add(1).ok_or(Fault::IdExhausted)?;
        }
        Ok(())
    }

    fn issue_tools(&mut self, step: &mut Step) -> Result<(), Fault> {
        let Phase::Tools(calls) = &mut self.phase else {
            return Err(Fault::CompletionKind);
        };
        let count = calls
            .len()
            .min(usize::try_from(self.config.max_parallel).unwrap_or(usize::MAX));
        let admitted = calls.drain(..count).collect::<Vec<_>>();
        if admitted.is_empty() {
            if let Some(tool_name) = self.tool_conclusion.take() {
                self.finish(step, Reason::ConcludedByTool { tool_name });
                return Ok(());
            }
            return self.next_model(step);
        }
        for call in admitted {
            if !self.ledger.start_tools(1) {
                return Ok(());
            }
            announce_tool(step, &call, self.config.emit_events);
            step.effects.push(Effect::Execute {
                id: self.next_id()?,
                call,
                step: self.steps,
                turn: self.config.turn,
            });
        }
        Ok(())
    }

    pub(super) fn emit_step_end(&self, step: &mut Step) {
        if self.config.emit_events {
            step.events.push(Event::StepEnd {
                turn: self.config.turn,
                step: self.steps,
            });
        }
    }

    pub(super) fn message(&mut self, role: &str, content: Vec<ContentBlock>, source: Value) -> Arc<Message> {
        let sequence = self.message_sequence;
        // A run's u32 effect space and bounded journal stop admission before the message space is exhausted.
        self.message_sequence = sequence.saturating_add(1);
        let seed = self.message_seed.as_deref().unwrap_or(&self.config.trace_id);
        let id = super::trace::message_id(b"agent-sdk run message\0", seed.as_bytes(), sequence);
        Arc::new(Message {
            role: role.into(),
            content,
            extra: ExtraFields::from_iter([("id".into(), json!(id)), ("source".into(), source)]),
        })
    }
}

pub(super) fn text_ends(step: &mut Step, assembled: &Assembly, incomplete: bool) {
    emit_ends(step, (&assembled.indexes, &assembled.blocks), incomplete, None);
}

fn emit_ends(
    step: &mut Step,
    (indexes, blocks): (&[u32], &[ContentBlock]),
    incomplete: bool,
    message: Option<&Arc<Message>>,
) {
    for (position, (&index, block)) in indexes.iter().zip(blocks).enumerate() {
        if block.kind != "text" {
            continue;
        }
        let Some(text) = block.fields.get("text").and_then(Value::as_str) else {
            continue;
        };
        let phase = match TextPhase::from_chunk(block.fields.get("phase")) {
            TextPhase::Unknown => TextPhase::FinalAnswer,
            phase => phase,
        };
        step.events.push(Event::TextEnd {
            index,
            text: message.map_or_else(|| text.to_owned().into(), |m| super::text::Text::block(m, position)),
            phase,
            incomplete: incomplete.then_some(true),
        });
    }
}

pub(super) fn announce_tool(step: &mut Step, call: &ToolCall, emit_events: bool) {
    step.history.push(HistoryEvent::ToolCall {
        call_id: call.call_id.clone(),
        name: call.tool_name.clone(),
        raw_arguments: call.raw_arguments.clone(),
    });
    if emit_events {
        step.events.push(Event::ToolCall { call: call.clone() });
    }
}
