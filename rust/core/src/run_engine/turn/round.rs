use super::admission::{AdmissionState, Limits};
use crate::{
    model::{ContentBlock, ExtraFields, FinishReason, KnownStreamChunk, StreamChunk, UsageCounters},
    run_engine::{
        CallEnd, Event, Fault, ModelStage, ReasoningKind, Step, TextPhase, ToolCall,
        model_assembly::Blocks,
        report::transport::{Settlement, Tally},
        usage::{Usage, UsageEvidence},
    },
};
use serde_json::Value;

/// What the host knows of a call's usage besides its stream.
pub(super) enum Accounted {
    Report(Box<UsageCounters>, bool),
    Attempts(Tally, bool),
}

/// What the chunk said that the run did not take. The provider has billed it all the same.
#[derive(Default)]
pub(super) struct Refused {
    usage: Option<UsageCounters>,
    pub(super) finish: Option<FinishReason>,
}

#[derive(Default)]
pub(in crate::run_engine) struct Round {
    pub(super) blocks: Blocks,
    pub(super) usage: Option<UsageCounters>,
    pub(super) refused: Refused,
    pub(super) accounted_usage: Option<Accounted>,
    earlier: Vec<crate::accounting::UsageValidation>,
    pub(super) attempts: Option<Box<Settlement>>,
    pub(super) finish: Option<FinishReason>,
    pub(super) replay: Option<Value>,
    pub(super) admission: AdmissionState,
    pub(super) reads: Option<super::model_read::ReadGate>,
    marker: crate::run_engine::deep::marker::StreamMarker,
    pub(super) last_text: Option<u64>,
    stage: ModelStage,
}

impl Round {
    pub(in crate::run_engine) fn new(limits: Limits) -> Self {
        Self {
            admission: AdmissionState::new(limits),
            reads: limits.deadlines.map(super::model_read::ReadGate::new),
            ..Self::default()
        }
    }

    pub(in crate::run_engine) fn with_model_stage(mut self, stage: ModelStage) -> Self {
        self.stage = stage;
        self
    }

    /// Keep the marker of a deep answer in the text.
    pub(in crate::run_engine) fn literal(mut self, literal: bool) -> Self {
        self.marker.literal = literal;
        self
    }

    /// The engine has closed the stream that it refused.
    pub(super) fn call_end(&self) -> Result<CallEnd, Fault> {
        if let Some(failure) = self.admission.failure() {
            let finish = self.refused.finish.as_ref().or(self.finish.as_ref());
            // A timer wins against a pending read. It cannot supply a terminal
            // receipt for the provider. A refused chunk instead closes between reads.
            return match failure.code.as_str() {
                "MODEL_TEARDOWN_TIMEOUT" => Ok(CallEnd::Stuck),
                "MODEL_TIMEOUT" if finish.is_none() => Ok(CallEnd::Silent),
                _ => super::tail::closed_call(finish),
            };
        }
        Ok(if self.finish.is_some() {
            CallEnd::Finished
        } else {
            CallEnd::Silent
        })
    }

    /// The last usage that the provider sent, also with a chunk that the run refused.
    pub(super) fn sent_usage(&self) -> Option<&UsageCounters> {
        self.refused.usage.as_ref().or(self.usage.as_ref())
    }

    pub(super) fn refuse(&mut self, chunk: StreamChunk) {
        match chunk {
            StreamChunk::Known(KnownStreamChunk::Usage { usage, .. }) => {
                self.retain_previous();
                self.refused.usage = Some(*usage);
            }
            StreamChunk::Known(KnownStreamChunk::Finish { reason, .. }) => self.refused.finish = Some(reason),
            _ => (),
        }
    }

    fn retain_previous(&mut self) {
        if let Some(usage) = self.sent_usage() {
            let counters = crate::run_engine::usage::validate(usage);
            self.earlier.push(counters);
        }
    }

    pub(super) fn record_usage_evidence(&mut self, usage: &mut Usage) -> UsageEvidence {
        let stream = self.refused.usage.as_ref().or(self.usage.as_ref());
        match self.accounted_usage.take() {
            Some(Accounted::Report(reported, exact)) => usage.record(Some(&reported), exact),
            Some(Accounted::Attempts(tally, expired)) => {
                let timeout = self
                    .admission
                    .failure()
                    .is_some_and(|f| f.code == "MODEL_TEARDOWN_TIMEOUT");
                let earlier = std::mem::take(&mut self.earlier);
                if let Some(settled) = tally.settle(earlier, stream, expired || timeout) {
                    let evidence = settled.charge(usage);
                    self.attempts = Some(settled);
                    evidence
                } else {
                    usage.add(stream)
                }
            }
            None => usage.add(stream),
        }
    }

    pub(super) fn apply(
        &mut self,
        (chunks, sizes): (Vec<StreamChunk>, Vec<usize>),
        step: &mut Step,
        emit_events: bool,
    ) -> Result<(), Fault> {
        if !sizes.is_empty() && sizes.len() != chunks.len() {
            return Err(Fault::CompletionCount);
        }
        let mut sizes = sizes.into_iter();
        for chunk in chunks {
            if self.admission.failure().is_some() {
                break;
            }
            let bytes = match sizes.next() {
                Some(bytes) => bytes,
                None => crate::run_engine::wire::encode(&chunk)
                    .map_err(|_| Fault::InvalidModelOutput)?
                    .len(),
            };
            if !self.admission.validate(&chunk) {
                self.refuse_invalid(chunk);
            } else if !self.admission.charge(bytes) {
                self.refuse(chunk);
            } else if self.admission.observable(&chunk) {
                self.chunk(chunk, step, emit_events)?;
            }
        }
        Ok(())
    }

    /// An invalid end of the stream tells nothing about the call.
    fn refuse_invalid(&mut self, chunk: StreamChunk) {
        if !matches!(chunk, StreamChunk::Known(KnownStreamChunk::Finish { .. })) {
            self.refuse(chunk);
        }
    }

    fn chunk(&mut self, chunk: StreamChunk, step: &mut Step, emit_events: bool) -> Result<(), Fault> {
        let chunk = match chunk {
            StreamChunk::Known(chunk) => chunk,
            StreamChunk::Extension { .. } => return Err(Fault::InvalidModelOutput),
        };
        match chunk {
            KnownStreamChunk::BlockStart { index, block_type, .. } => self.blocks.open(index, &block_type),
            KnownStreamChunk::BlockEnd { index, mut block, .. } => {
                if self.stage == ModelStage::Process && block.kind == "text" {
                    block.fields.insert("phase".into(), Value::String("commentary".into()));
                }
                self.blocks.complete(index, block);
            }
            KnownStreamChunk::TextDelta { index, text, extra } => {
                self.text_delta((index, text, extra.get("phase")), emit_events.then_some(step));
            }
            KnownStreamChunk::ReasoningDelta { index, text, extra } => {
                self.blocks.text(index, ("reasoning", &text), extra.get("kind"));
                if emit_events {
                    let kind = ReasoningKind::from_chunk(extra.get("kind"));
                    step.events.push(Event::ReasoningDelta { index, text, kind });
                }
            }
            KnownStreamChunk::ImageDelta {
                item_id,
                data,
                media_type,
                extra,
                ..
            } if emit_events => step.events.push(image_event(item_id, data, media_type, &extra)),
            KnownStreamChunk::ToolCallDelta {
                index,
                id,
                arguments_delta,
                extra,
            } => {
                self.blocks.tool(
                    index,
                    (&id, extra.get("name").and_then(Value::as_str), &arguments_delta),
                );
            }
            KnownStreamChunk::Usage { usage, .. } => self.record_usage(step, usage, emit_events),
            KnownStreamChunk::UsageProgress { usage, extra } if emit_events => step.events.push(Event::UsageProgress {
                usage,
                attempt_id: extra.get("attemptId").and_then(Value::as_str).map(str::to_owned),
            }),
            KnownStreamChunk::UsageProgress { .. } | KnownStreamChunk::ImageDelta { .. } => {}
            KnownStreamChunk::Finish { reason, mut extra } => {
                self.finish = Some(reason);
                self.replay = extra.remove("replayState");
            }
        }
        Ok(())
    }

    fn text_delta(&mut self, (index, text, phase): (u64, String, Option<&Value>), output: Option<&mut Step>) {
        let commentary;
        let phase = if self.stage == ModelStage::Process {
            commentary = Value::String("commentary".into());
            Some(&commentary)
        } else {
            phase
        };
        self.blocks.text(index, ("text", &text), phase);
        if let Some(step) = output {
            let phase = TextPhase::from_chunk(phase);
            self.last_text = Some(index);
            let text = self.marker.push(text);
            if !text.is_empty() {
                step.events.push(Event::TextDelta { index, text, phase });
            }
        }
    }

    pub(super) fn complete(&self) -> bool {
        self.admission.failure().is_none()
            && self
                .finish
                .as_ref()
                .is_none_or(|reason| !matches!(reason.kind.as_str(), "error" | "aborted" | "max-tokens"))
    }

    /// The held end of a complete reply, with the index of its text.
    pub(super) fn take_tail(&mut self, complete: bool) -> Option<(u64, String)> {
        let text = self.marker.finish();
        self.last_text
            .filter(|_| complete && !text.is_empty())
            .map(|index| (index, text))
    }

    fn record_usage(&mut self, step: &mut Step, usage: Box<UsageCounters>, emit_events: bool) {
        if emit_events {
            step.events.push(Event::Usage { usage: usage.clone() });
        }
        self.retain_previous();
        self.usage = Some(*usage);
    }

    pub(in crate::run_engine) fn message_text(blocks: &[ContentBlock]) -> Option<std::borrow::Cow<'_, str>> {
        let texts = blocks.iter().filter(|block| block.kind == "text");
        let phase = |block: &ContentBlock| TextPhase::from_chunk(block.fields.get("phase"));
        let has_answer = texts
            .clone()
            .any(|block| matches!(phase(block), TextPhase::FinalAnswer));
        let mut selected = texts
            .filter(|block| {
                let phase = phase(block);
                if has_answer {
                    matches!(phase, TextPhase::FinalAnswer)
                } else {
                    !matches!(phase, TextPhase::Commentary)
                }
            })
            .filter_map(|block| block.fields.get("text").and_then(Value::as_str))
            .filter(|value| !value.is_empty());
        let first = selected.next()?;
        let Some(second) = selected.next() else {
            return Some(first.into());
        };
        let mut combined = first.to_owned();
        combined.push_str(second);
        combined.extend(selected);
        Some(combined.into())
    }

    pub(super) fn calls(blocks: &[ContentBlock]) -> Result<Vec<ToolCall>, Fault> {
        let mut calls = Vec::new();
        for block in blocks.iter().filter(|block| block.kind == "tool-call") {
            let read = |key| {
                block
                    .fields
                    .get(key)
                    .and_then(Value::as_str)
                    .ok_or(Fault::InvalidToolCall)
            };
            let id = read("id")?;
            let name = read("name")?;
            if id.is_empty() {
                return Err(Fault::InvalidToolCall);
            }
            let arguments = read("arguments")?;
            calls.push(ToolCall {
                call_id: id.to_owned(),
                tool_name: name.to_owned(),
                raw_arguments: arguments.to_owned(),
            });
        }
        Ok(calls)
    }
}

fn image_event(item_id: String, data: String, media_type: String, extra: &ExtraFields) -> Event {
    Event::ImageDelta {
        item_id,
        data,
        media_type,
        partial_index: extra
            .get("partialIndex")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
    }
}
