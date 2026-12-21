use super::*;

literals! {
    internal inline WireDeltaSignatureDeltaType {
        SignatureDelta => "signature_delta",
    }
}

record! {
    #[doc = "Arrives once, immediately before `content_block_stop`, for a thinking block."]
    internal inline data WireDeltaSignatureDelta {
        mutable r#type: WireDeltaSignatureDeltaType => "type";
        mutable signature: String => "signature";
    }
}

type_docs! {
    WireDeltaSignatureDeltaDocs,
    "Arrives once, immediately before `content_block_stop`, for a thinking block.",
}

literals! {
    internal inline WireDeltaCitationsDeltaType {
        CitationsDelta => "citations_delta",
    }
}

record! {
    internal inline data WireDeltaCitationsDelta {
        mutable r#type: WireDeltaCitationsDeltaType => "type";
        mutable citation: WireCitation => "citation";
    }
}

union! {
    #[doc = "Incremental updates to an open content block."]
    exported named data WireDelta as
        Either<
            WireDeltaTextDelta,
            Either<
                WireDeltaInputJsonDelta,
                Either<
                    WireDeltaThinkingDelta,
                    Either<
                        Documented<WireDeltaSignatureDeltaDocs, WireDeltaSignatureDelta>,
                        WireDeltaCitationsDelta,
                    >,
                >,
            >,
        > {
        TextDelta(WireDeltaTextDelta),
        InputJsonDelta(WireDeltaInputJsonDelta),
        ThinkingDelta(WireDeltaThinkingDelta),
        SignatureDelta(WireDeltaSignatureDelta),
        CitationsDelta(WireDeltaCitationsDelta),
    }
}

literals! {
    internal inline WireStreamEventMessageStartType {
        MessageStart => "message_start",
    }
}

record! {
    internal inline data WireStreamEventMessageStartMessage {
        mutable id: String => "id", "Option::is_none";
        mutable model: String => "model", "Option::is_none";
        mutable usage: WireUsage => "usage", "Option::is_none";
    }
}

record! {
    internal inline data WireStreamEventMessageStart {
        mutable r#type: WireStreamEventMessageStartType => "type";
        mutable message: WireStreamEventMessageStartMessage => "message";
    }
}

literals! {
    internal inline WireStreamEventContentBlockStartType {
        ContentBlockStart => "content_block_start",
    }
}

record! {
    internal inline data WireStreamEventContentBlockStart {
        mutable r#type: WireStreamEventContentBlockStartType => "type";
        mutable index: f64 => "index";
        mutable content_block: WireResponseBlock => "content_block";
    }
}

literals! {
    internal inline WireStreamEventContentBlockDeltaType {
        ContentBlockDelta => "content_block_delta",
    }
}

record! {
    internal inline data WireStreamEventContentBlockDelta {
        mutable r#type: WireStreamEventContentBlockDeltaType => "type";
        mutable index: f64 => "index";
        mutable delta: WireDelta => "delta";
    }
}

literals! {
    internal inline WireStreamEventContentBlockStopType {
        ContentBlockStop => "content_block_stop",
    }
}

record! {
    internal inline data WireStreamEventContentBlockStop {
        mutable r#type: WireStreamEventContentBlockStopType => "type";
        mutable index: f64 => "index";
    }
}

literals! {
    internal inline WireStreamEventMessageDeltaType {
        MessageDelta => "message_delta",
    }
}

record! {
    internal inline data WireStreamEventMessageDeltaDelta {
        mutable stop_reason: Either<WireStopReason, Null> => "stop_reason", "Option::is_none";
        mutable stop_sequence: Either<String, Null> => "stop_sequence", "Option::is_none";
    }
}

record! {
    internal inline data WireStreamEventMessageDelta {
        mutable r#type: WireStreamEventMessageDeltaType => "type";
        mutable delta: WireStreamEventMessageDeltaDelta => "delta";
        mutable usage: WireUsage => "usage", "Option::is_none";
    }
}

literals! {
    internal inline WireStreamEventMessageStopType {
        MessageStop => "message_stop",
    }
}

record! {
    internal inline data WireStreamEventMessageStop {
        mutable r#type: WireStreamEventMessageStopType => "type";
    }
}

literals! {
    internal inline WireStreamEventPingType {
        Ping => "ping",
    }
}

record! {
    internal inline data WireStreamEventPing {
        mutable r#type: WireStreamEventPingType => "type";
    }
}

literals! {
    internal inline WireStreamEventErrorType {
        Error => "error",
    }
}

record! {
    internal inline data WireStreamEventError {
        mutable r#type: WireStreamEventErrorType => "type";
        mutable error: WireErrorBody => "error";
    }
}

union! {
    #[doc = "The streaming event union."]
    exported named data WireStreamEvent {
        MessageStart(WireStreamEventMessageStart),
        ContentBlockStart(WireStreamEventContentBlockStart),
        ContentBlockDelta(WireStreamEventContentBlockDelta),
        ContentBlockStop(WireStreamEventContentBlockStop),
        MessageDelta(WireStreamEventMessageDelta),
        MessageStop(WireStreamEventMessageStop),
        Ping(WireStreamEventPing),
        Error(WireStreamEventError),
    }
}

record! {
    #[doc = "The error payload, in both HTTP error bodies and mid-stream `error` events."]
    exported named data WireErrorBody {
        mutable r#type: String => "type", "Option::is_none";
        mutable message: String => "message", "Option::is_none";
    }
}

literals! {
    internal inline WireErrorResponseType {
        Error => "error",
    }
}

record! {
    #[doc = "An HTTP error response body."]
    exported named data WireErrorResponse {
        mutable r#type: WireErrorResponseType => "type", "Option::is_none";
        mutable error: WireErrorBody => "error", "Option::is_none";
    }
}

publish! {
    emit_0
    #[doc = "The Anthropic Messages API wire shapes."]
    #[doc = ""]
    #[doc = "These types never leave this folder. Keeping the vendor vocabulary quarantined"]
    #[doc = "here is what lets `serialize`/`translate` be the only two places that need"]
    #[doc = "updating when the API changes, and it stops provider-specific field names from"]
    #[doc = "leaking into the core."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/providers/anthropic/wire"]
    imports []
    items [
        WireImageSource,
        WireDocumentSource,
        WireCacheControl,
        WireRequestBlock,
        WireServerToolUseBlock,
        WireWebSearchToolResultBlock,
        WireCitation,
        WireToolResultContent,
        WireMessage,
        WireFunctionTool,
        WireWebSearchTool,
        WireTool,
        WireSystemBlock,
        WireToolChoice,
        WireThinking,
        WireOutputConfig,
        WireRequest,
        WireUsage,
        WireStopReason,
        WireResponseBlock,
        WireDelta,
        WireStreamEvent,
        WireErrorBody,
        WireErrorResponse,
    ]
}
