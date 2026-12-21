//! Core contract schema for `stream/chunk.ts`.

use crate::public_types::AssistantTextPhase;
use crate::public_types::ContentBlock;
use crate::public_types::ContentBlockType;
use crate::public_types::ImageMediaType;
use crate::public_types::ReasoningKind;
use crate::public_types::*;
native_use!(crate::public_types::contracts::observation::usage::UsageCounters);
schema_ref!(data ModelFailure [ModelFailure] => "ModelFailure");
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");

literals! {
    internal inline FinishReasonMapStopKindValue {
        Stop => "stop",
    }
}

record! {
    internal inline data FinishReasonMapStopShape {
        mutable kind: FinishReasonMapStopKindValue => "kind";
    }
}

literals! {
    internal inline FinishReasonMapToolCallsKindValue {
        ToolCalls => "tool-calls",
    }
}

record! {
    internal inline data FinishReasonMapToolCallsShape {
        mutable kind: FinishReasonMapToolCallsKindValue => "kind";
    }
}

literals! {
    internal inline FinishReasonMapMaxTokensKindValue {
        MaxTokens => "max-tokens",
    }
}

record! {
    internal inline data FinishReasonMapMaxTokensShape {
        mutable kind: FinishReasonMapMaxTokensKindValue => "kind";
    }
}

literals! {
    internal inline FinishReasonMapAbortedKindValue {
        Aborted => "aborted",
    }
}

record! {
    internal inline data FinishReasonMapAbortedShape {
        mutable kind: FinishReasonMapAbortedKindValue => "kind";
        mutable failure: ModelFailure => "failure";
    }
}

literals! {
    internal inline FinishReasonMapErrorKindValue {
        Error => "error",
    }
}

record! {
    internal inline data FinishReasonMapErrorShape {
        mutable kind: FinishReasonMapErrorKindValue => "kind";
        mutable failure: ModelFailure => "failure";
    }
}

record! {
    #[doc = "Why a model response stopped. Merge-extensible, so an adapter can surface a"]
    #[doc = "provider-specific reason without a core release."]
    #[doc = ""]
    #[doc = "`aborted` and `error` carry their failure inline because a stream that fails"]
    #[doc = "still has to END — a thrown exception mid-iteration would strand whatever text"]
    #[doc = "had already been assembled."]
    exported named data FinishReasonMap {
        quoted stop: FinishReasonMapStopShape => "stop";
        quoted tool_calls: FinishReasonMapToolCallsShape => "tool-calls";
        quoted max_tokens: FinishReasonMapMaxTokensShape => "max-tokens";
        quoted aborted: FinishReasonMapAbortedShape => "aborted";
        quoted error: FinishReasonMapErrorShape => "error";
    }
}

union! {
    #[doc = "Any known finish reason. Switch on `kind` and fall through unknowns."]
    exported named data FinishReason as Index<FinishReasonMap, KeyOf<FinishReasonMap>> {
        Stop(Box<FinishReasonMapStopShape>),
        ToolCalls(Box<FinishReasonMapToolCallsShape>),
        MaxTokens(Box<FinishReasonMapMaxTokensShape>),
        Aborted(Box<FinishReasonMapAbortedShape>),
        Error(Box<FinishReasonMapErrorShape>),
    }
}

record! {
    #[doc = "Token accounting for one model call."]
    #[doc = ""]
    #[doc = "Counts are DISJOINT, which is the one thing to get right here: `inputTokens` is"]
    #[doc = "UNCACHED input only, and cached input is reported separately, so billed input is"]
    #[doc = "the sum of the three. Providers disagree — some fold cache hits into a single"]
    #[doc = "prompt total — and the adapter subtracts them back out to honour this"]
    #[doc = "convention. Without it, every cost calculation double-counts cache hits."]
    exported named data TokenUsage {
        #[doc = "Uncached input tokens."]
        mutable input_tokens: f64 => "inputTokens";
        mutable output_tokens: f64 => "outputTokens";
        #[doc = "Exact full-call total."]
        #[doc = ""]
        #[doc = "Set only when authoritative: preserved from a provider total, or derived from"]
        #[doc = "aggregate counters that agree. Omitted rather than guessed."]
        mutable total_tokens: f64 => "totalTokens", "Option::is_none";
        mutable cache_read_tokens: f64 => "cacheReadTokens", "Option::is_none";
        mutable cache_write_tokens: f64 => "cacheWriteTokens", "Option::is_none";
        mutable reasoning_tokens: f64 => "reasoningTokens", "Option::is_none";
    }
}

record! {
    #[doc = "Adapter-private lossless-JSON state for replaying a successful response."]
    #[doc = ""]
    #[doc = "Carried by the terminal `finish` chunk and stored on the assembled message."]
    #[doc = "Both halves stay opaque above the adapter; only the SPLIT is shared vocabulary,"]
    #[doc = "which is what lets assembly keep stored metadata aligned with stored content"]
    #[doc = "without understanding either half."]
    exported named data ReplayEnvelope {
        #[doc = "Response-level adapter-private metadata (ids, native stop reason)."]
        mutable response: Unknown => "response";
        #[doc = "Per-block adapter-private metadata, one entry per emitted block in first-seen"]
        #[doc = "stream order."]
        #[doc = ""]
        #[doc = "When assembly drops a block it drops the entry at the same position. An"]
        #[doc = "envelope whose length does not match the emitted block count is discarded"]
        #[doc = "whole, because a misaligned mapping is worse than none. An adapter whose"]
        #[doc = "metadata is independent of block structure omits this field."]
        mutable blocks: ReadonlyArray<Unknown> => "blocks", "Option::is_none";
    }
}

literals! {
    internal inline StreamChunkBlockStartTypeValue {
        BlockStart => "block-start",
    }
}

record! {
    internal inline data StreamChunkBlockStartShape {
        mutable r#type: StreamChunkBlockStartTypeValue => "type";
        mutable index: f64 => "index";
        mutable block_type: ContentBlockType => "blockType";
    }
}

literals! {
    internal inline StreamChunkTextDeltaTypeValue {
        TextDelta => "text-delta",
    }
}

record! {
    internal inline data StreamChunkTextDeltaShape {
        mutable r#type: StreamChunkTextDeltaTypeValue => "type";
        mutable index: f64 => "index";
        mutable text: String => "text";
        mutable phase: AssistantTextPhase => "phase", "Option::is_none";
    }
}

literals! {
    internal inline StreamChunkReasoningDeltaTypeValue {
        ReasoningDelta => "reasoning-delta",
    }
}

record! {
    internal inline data StreamChunkReasoningDeltaShape {
        mutable r#type: StreamChunkReasoningDeltaTypeValue => "type";
        mutable index: f64 => "index";
        mutable text: String => "text";
        mutable kind: ReasoningKind => "kind", "Option::is_none";
    }
}

literals! {
    internal inline StreamChunkImageDeltaTypeValue {
        ImageDelta => "image-delta",
    }
}

record! {
    internal inline data StreamChunkImageDeltaShape {
        mutable r#type: StreamChunkImageDeltaTypeValue => "type";
        mutable index: f64 => "index";
        mutable item_id: String => "itemId";
        mutable data: String => "data";
        mutable media_type: ImageMediaType => "mediaType";
        mutable partial_index: f64 => "partialIndex", "Option::is_none";
    }
}

literals! {
    internal inline StreamChunkToolCallDeltaTypeValue {
        ToolCallDelta => "tool-call-delta",
    }
}

record! {
    internal inline data StreamChunkToolCallDeltaShape {
        mutable r#type: StreamChunkToolCallDeltaTypeValue => "type";
        mutable index: f64 => "index";
        mutable id: ToolCallId => "id";
        mutable name: String => "name", "Option::is_none";
        mutable arguments_delta: String => "argumentsDelta";
    }
}

literals! {
    internal inline StreamChunkBlockEndTypeValue {
        BlockEnd => "block-end",
    }
}

record! {
    internal inline data StreamChunkBlockEndShape {
        mutable r#type: StreamChunkBlockEndTypeValue => "type";
        mutable index: f64 => "index";
        mutable block: ContentBlock => "block";
    }
}

literals! {
    internal inline StreamChunkUsageTypeValue {
        Usage => "usage",
    }
}

record! {
    internal inline data StreamChunkUsageShape {
        mutable r#type: StreamChunkUsageTypeValue => "type";
        mutable usage: TokenUsage => "usage";
    }
}

literals! {
    internal inline StreamChunkUsageProgressTypeValue {
        UsageProgress => "usage-progress",
    }
}

record! {
    internal inline data StreamChunkUsageProgressShape {
        mutable r#type: StreamChunkUsageProgressTypeValue => "type";
        mutable usage: UsageCounters as Partial<TokenUsage> => "usage";
        mutable attempt_id: String => "attemptId", "Option::is_none";
    }
}

literals! {
    internal inline StreamChunkFinishTypeValue {
        Finish => "finish",
    }
}

record! {
    internal inline data StreamChunkFinishShape {
        mutable r#type: StreamChunkFinishTypeValue => "type";
        mutable reason: FinishReason => "reason";
        #[doc = "Replay metadata for a successful response; see {@link ReplayEnvelope}."]
        mutable replay_state: ReplayEnvelope => "replayState", "Option::is_none";
    }
}

union! {
    #[doc = "The raw streaming protocol every adapter emits."]
    #[doc = ""]
    #[doc = "Contract adapters must honour:"]
    #[doc = "- `index` correlates the deltas of interleaved blocks. It is adapter-assigned in"]
    #[doc = "  first-seen order and need not match any provider's own numbering."]
    #[doc = "- `block-end` carries the AUTHORITATIVE assembled block, so a consumer that"]
    #[doc = "  trusts it never has to re-derive one from deltas."]
    #[doc = "- `usage` precedes the terminal `finish`, and NOTHING follows `finish`."]
    #[doc = "- tool arguments stay raw JSON strings."]
    #[doc = ""]
    #[doc = "An adapter may throw, but the registry normalizes that into a terminal `error`"]
    #[doc = "or `aborted` finish before a consumer ever sees it."]
    exported named data StreamChunk {
        BlockStart(Box<StreamChunkBlockStartShape>),
        TextDelta(Box<StreamChunkTextDeltaShape>),
        ReasoningDelta(Box<StreamChunkReasoningDeltaShape>),
        ImageDelta(Box<StreamChunkImageDeltaShape>),
        ToolCallDelta(Box<StreamChunkToolCallDeltaShape>),
        BlockEnd(Box<StreamChunkBlockEndShape>),
        Usage(Box<StreamChunkUsageShape>),
        UsageProgress(Box<StreamChunkUsageProgressShape>),
        Finish(Box<StreamChunkFinishShape>),
    }
}

publish_schema! {
    emit {
        comment("The streaming protocol every adapter emits, and the values it carries.", "",
            "@module ai-agent-sdk/core/stream/chunk");
        link(type_only [[ModelFailure]] from "../errors/failure.ts");
        link(type_only [[AssistantTextPhase], [ContentBlock], [ContentBlockType], [ImageMediaType],
            [ReasoningKind]] from "../message/content.ts");
        link(type_only [[ToolCallId]] from "../primitives/brand.ts");
        item(FinishReasonMap);
        item(FinishReason);
        item(TokenUsage);
        item(ReplayEnvelope);
        item(StreamChunk);
    }
}
