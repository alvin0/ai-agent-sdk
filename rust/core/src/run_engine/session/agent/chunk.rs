//! Typed model outputs converted directly to the engine's existing stream contract.
use super::{Error, ReasoningBlock, ReplayState, Usage};
use crate::model::{ContentBlock, ExtraFields, FinishReason, KnownStreamChunk, StreamChunk};
use crate::run_engine::ReasoningKind;
use serde_json::{Value, json};

/// How a model stopped generating.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Finish {
    /// Normal completion.
    Stop,
    /// The assistant requested tool calls.
    ToolCalls,
    /// Output token limit.
    MaxTokens,
    /// The provider cancelled the request.
    Aborted,
}

impl Finish {
    /// Stable finish reason.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::ToolCalls => "tool-calls",
            Self::MaxTokens => "max-tokens",
            Self::Aborted => "aborted",
        }
    }
}

/// A provider sends one item per block update, usage record or finish.
#[derive(Debug)]
#[non_exhaustive]
pub enum Chunk {
    /// Start a text block at this index.
    TextStart(u64),
    /// Append incremental text.
    Delta { index: u64, text: String },
    /// Close a text block with its complete text.
    TextEnd { index: u64, text: String },
    /// Begin reasoning at this index. No text or classification is implied.
    ReasoningStart(u64),
    /// Incremental reasoning text.
    ReasoningDelta {
        /// Response block index.
        index: u64,
        /// Additional text for this block.
        text: String,
        /// Defaults to unknown for unclassified reasoning.
        kind: ReasoningKind,
    },
    /// Close a reasoning block with the authoritative text and its private provider state.
    ReasoningEnd {
        /// Response block index.
        index: u64,
        /// Complete block, with no provider state by default.
        block: ReasoningBlock,
    },
    /// A complete image block returned by the model.
    Image {
        /// Zero-based position within the response.
        index: u64,
        /// Data or reference supplied by the model.
        image: super::Image,
    },
    /// One complete tool invocation.
    ToolCall {
        index: u64,
        id: String,
        name: String,
        arguments: Value,
    },
    /// Original argument text retained for validation and replay.
    RawToolCall {
        /// Position in this response.
        index: u64,
        /// The provider's invocation ID.
        id: String,
        /// The tool name emitted by the model.
        name: String,
        /// Exact argument bytes as UTF-8. May be incomplete or invalid JSON.
        arguments: String,
    },
    /// The provider's token counts for this call.
    Usage(Usage),
    /// Cumulative provisional usage for the current attempt.
    UsageProgress(Usage),
    /// Model failure preserving status, retry delay and the provider request id.
    Failure(crate::run_engine::ModelFailure),
    /// The provider stopped generating.
    Finish(Finish),
    /// Successful response with adapter metadata. Use [Self::Finish] when none was supplied.
    FinishWithReplay {
        /// Provider stop reason.
        reason: Finish,
        /// Response and optional block metadata for subsequent requests.
        replay: ReplayState,
    },
}

impl Chunk {
    /// Publish one image block at the given position.
    pub fn image(index: u32, image: super::Image) -> Self {
        Self::Image {
            index: index.into(),
            image,
        }
    }

    /// Begin a text block.
    pub fn text_start(index: u32) -> Self {
        Self::TextStart(index.into())
    }

    /// Append to a text block.
    pub fn delta(index: u32, text: impl Into<String>) -> Self {
        Self::Delta {
            index: index.into(),
            text: text.into(),
        }
    }

    /// Close a text block.
    pub fn text_end(index: u32, text: impl Into<String>) -> Self {
        Self::TextEnd {
            index: index.into(),
            text: text.into(),
        }
    }

    /// Supply a complete tool call.
    pub fn tool_call(index: u32, id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        Self::ToolCall {
            index: index.into(),
            id: id.into(),
            name: name.into(),
            arguments,
        }
    }

    /// Supply original JSON text. Invalid arguments reach normal tool validation.
    pub fn raw_call(index: u32, id: impl Into<String>, name: impl Into<String>, arguments: impl Into<String>) -> Self {
        Self::RawToolCall {
            index: index.into(),
            id: id.into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    /// Report tokens used.
    pub const fn usage(input: u64, output: u64) -> Self {
        Self::Usage(Usage::new(input, output))
    }

    /// Stable chunk type.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::TextStart(_) | Self::ReasoningStart(_) => "block-start",
            Self::Delta { .. } => "text-delta",
            Self::ReasoningDelta { .. } => "reasoning-delta",
            Self::ReasoningEnd { .. }
            | Self::TextEnd { .. }
            | Self::Image { .. }
            | Self::ToolCall { .. }
            | Self::RawToolCall { .. } => "block-end",
            Self::Usage(_) => "usage",
            Self::UsageProgress(_) => "usage-progress",
            Self::Failure(_) | Self::Finish(_) | Self::FinishWithReplay { .. } => "finish",
        }
    }

    pub(crate) fn engine(self) -> KnownStreamChunk {
        let extra = ExtraFields::new();
        let start = |index, kind: &str| KnownStreamChunk::BlockStart {
            index,
            block_type: kind.into(),
            extra: ExtraFields::new(),
        };
        let end = |index, block| KnownStreamChunk::BlockEnd {
            index,
            block,
            extra: ExtraFields::new(),
        };
        match self {
            Self::ReasoningStart(index) => start(index, "reasoning"),
            Self::ReasoningDelta { index, text, kind } => KnownStreamChunk::ReasoningDelta {
                index,
                text,
                extra: kind.fields(),
            },
            Self::ReasoningEnd { index, block } => end(index, block.into()),
            Self::FinishWithReplay { reason, replay } => KnownStreamChunk::Finish {
                reason: FinishReason::new(reason.kind()),
                extra: replay.into_fields(),
            },
            Self::TextStart(index) => start(index, "text"),
            Self::Delta { index, text } => KnownStreamChunk::TextDelta { index, text, extra },
            Self::Image { index, image } => end(index, image.into()),
            Self::TextEnd { index, text } => KnownStreamChunk::BlockEnd {
                index,
                extra,
                block: ContentBlock {
                    kind: "text".into(),
                    fields: ExtraFields::from_iter([("text".into(), text.into())]),
                },
            },
            Self::RawToolCall {
                index,
                id,
                name,
                arguments,
            } => end(index, ContentBlock::raw_tool_call(id, name, arguments)),
            Self::ToolCall {
                index,
                id,
                name,
                arguments,
            } => end(index, ContentBlock::tool_call(id, name, arguments)),
            Self::UsageProgress(usage) => KnownStreamChunk::UsageProgress {
                usage: Box::new(usage.into()),
                extra,
            },
            Self::Usage(usage) => KnownStreamChunk::Usage {
                usage: Box::new(usage.into()),
                extra,
            },
            Self::Failure(failure) => failure_chunk(json!(failure)),
            Self::Finish(reason) => KnownStreamChunk::Finish {
                reason: FinishReason::new(reason.kind()),
                extra,
            },
        }
    }
}

fn failure_chunk(failure: Value) -> KnownStreamChunk {
    let mut reason = FinishReason::new("error");
    reason.fields.insert("failure".into(), failure);
    KnownStreamChunk::Finish {
        reason,
        extra: ExtraFields::new(),
    }
}

fn model_failure(error: Error) -> Value {
    match error {
        Error::Model {
            code,
            message,
            retryable,
            retry_after,
            status,
        } => {
            let mut fields = json!({"code":code, "message":message, "retryable":retryable});
            if let Some(map) = fields.as_object_mut() {
                if let Some(status) = status {
                    map.insert("status".into(), status.into());
                }
                if let Some(delay) = retry_after {
                    map.insert("providerRetryAfterMs".into(), (delay.as_secs_f64() * 1000.0).into());
                }
            }
            fields
        }
        other => json!({"code":"MODEL_FAILED", "message":other.to_string()}),
    }
}

pub(super) fn read(item: Result<Chunk, Error>) -> StreamChunk {
    StreamChunk::Known(match item {
        Ok(chunk) => chunk.engine(),
        Err(error) => failure_chunk(model_failure(error)),
    })
}

/// What woke the provider read.
pub enum ModelPoll {
    /// An item, failure, or end of stream.
    Item(Option<Result<Chunk, Error>>),
    /// The requested timer elapsed.
    Timer,
}

impl crate::run_engine::Completion {
    /// A provider read, with absence denoting EOF. A failed read ends the stream.
    pub fn model_read(id: crate::run_engine::EffectId, item: Option<Result<Chunk, Error>>) -> Result<Self, Error> {
        let eof = item.as_ref().is_none_or(Result::is_err);
        let chunks: Vec<_> = item.into_iter().map(read).collect();
        let sizes = chunks
            .iter()
            .map(crate::run_engine::wire::message_bytes)
            .collect::<Result<_, _>>()?;
        Ok(Self::Model {
            id,
            chunks,
            eof,
            wait: None,
            sizes,
        })
    }

    /// The host observed a model read or a timer wakeup at the given instants.
    pub fn timed_read(
        id: crate::run_engine::EffectId,
        poll: ModelPoll,
        started: f64,
        (opened, now): (f64, f64),
    ) -> Result<Self, Error> {
        use crate::run_engine::turn::ReadReceipt;
        let (mut completion, receipt) = match poll {
            ModelPoll::Item(item) => (
                Self::model_read(id, item)?,
                ReadReceipt::completed(started, opened, now),
            ),
            ModelPoll::Timer => (
                Self::Model {
                    id,
                    chunks: vec![],
                    sizes: vec![],
                    eof: false,
                    wait: None,
                },
                ReadReceipt::wake(started, opened, now),
            ),
        };
        if let Self::Model { wait, eof: false, .. } = &mut completion {
            *wait = Some(receipt);
        }
        Ok(completion)
    }

    /// The rejected stream has been dropped by its owner.
    pub fn closed(id: crate::run_engine::EffectId) -> Self {
        Self::ModelClosed {
            id,
            close: crate::run_engine::turn::ModelClose::Closed,
        }
    }
}
