use super::*;

record! {
    exported named data WireStepData {
        mutable r#type: String => "type", "Option::is_none";
        mutable content: Unknown => "content", "Option::is_none";
        mutable summary: Unknown => "summary", "Option::is_none";
        mutable signature: String => "signature", "Option::is_none";
        mutable id: String => "id", "Option::is_none";
        mutable name: String => "name", "Option::is_none";
        mutable arguments: Unknown => "arguments", "Option::is_none";
    }
}

record! {
    exported named data WireDelta {
        mutable r#type: String => "type", "Option::is_none";
        mutable text: String => "text", "Option::is_none";
        mutable arguments: String => "arguments", "Option::is_none";
        mutable signature: String => "signature", "Option::is_none";
        mutable content: Unknown => "content", "Option::is_none";
        mutable annotations: Unknown => "annotations", "Option::is_none";
    }
}

record! {
    exported named data WireUsage {
        mutable total_input_tokens: f64 => "total_input_tokens", "Option::is_none";
        mutable total_output_tokens: f64 => "total_output_tokens", "Option::is_none";
        mutable total_cached_tokens: f64 => "total_cached_tokens", "Option::is_none";
        mutable total_thought_tokens: f64 => "total_thought_tokens", "Option::is_none";
        mutable total_tool_use_tokens: f64 => "total_tool_use_tokens", "Option::is_none";
        mutable total_tokens: f64 => "total_tokens", "Option::is_none";
    }
}

record! {
    exported named data WireInteraction {
        mutable id: String => "id", "Option::is_none";
        mutable status: String => "status", "Option::is_none";
        mutable usage: Either<WireUsage, Null> => "usage", "Option::is_none";
    }
}

record! {
    exported named data WireError {
        mutable code: String => "code", "Option::is_none";
        mutable message: String => "message", "Option::is_none";
    }
}

record! {
    exported named data WireStreamEvent {
        mutable event_type: String => "event_type", "Option::is_none";
        mutable index: f64 => "index", "Option::is_none";
        mutable step: WireStepData => "step", "Option::is_none";
        mutable delta: WireDelta => "delta", "Option::is_none";
        mutable interaction: WireInteraction => "interaction", "Option::is_none";
        mutable error: WireError => "error", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        GeminiInteractionsDialect,
        WireTextContent,
        WireImageContent,
        WireDocumentContent,
        WireContent,
        WireStep,
        WireFunctionTool,
        WireGoogleSearchTool,
        WireTool,
        WireToolChoice,
        WireGenerationConfig,
        WireResponseFormat,
        WireRequest,
        GeminiThoughtState,
        WireAnnotation,
        WireStepData,
        WireDelta,
        WireUsage,
        WireInteraction,
        WireError,
        WireStreamEvent,
    ]
}
