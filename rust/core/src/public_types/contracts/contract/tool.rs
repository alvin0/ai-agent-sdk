//! Core contract schema for `contract/tool.ts`.

use crate::public_types::*;

record! {
    #[doc = "JSON-Schema description of one application function executed by the host."]
    exported named data ToolSchema {
        readonly name: String => "name";
        readonly description: String => "description";
        #[doc = "JSON Schema object describing the arguments."]
        readonly parameters: Readonly<Record<String, Unknown>> => "parameters";
    }
}

record! {
    #[doc = "Approximate user location used to improve a provider-native web search."]
    exported named data WebSearchLocation {
        readonly city: String => "city", "Option::is_none";
        readonly region: String => "region", "Option::is_none";
        readonly country: String => "country", "Option::is_none";
        readonly timezone: String => "timezone", "Option::is_none";
    }
}

literals! {
    internal inline NativeWebSearchToolTypeValue {
        Native => "native",
    }
}

literals! {
    internal inline NativeWebSearchToolNameValue {
        WebSearch => "web-search",
    }
}

literals! {
    internal inline NativeWebSearchToolSearchContextSizeValue {
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

record! {
    #[doc = "Web search executed inside the provider response, not by the host scheduler."]
    exported named data NativeWebSearchTool {
        readonly r#type: NativeWebSearchToolTypeValue => "type";
        readonly name: NativeWebSearchToolNameValue => "name";
        readonly search_context_size: NativeWebSearchToolSearchContextSizeValue => "searchContextSize",
            "Option::is_none";
        readonly allowed_domains: ReadonlyArray<String> => "allowedDomains", "Option::is_none";
        readonly blocked_domains: ReadonlyArray<String> => "blockedDomains", "Option::is_none";
        readonly user_location: WebSearchLocation => "userLocation", "Option::is_none";
        readonly max_uses: f64 => "maxUses", "Option::is_none";
        #[doc = "What the search may return; `['text']` when unset. Adding `image` lets it"]
        #[doc = "return images the model can see and cite. A provider that cannot search"]
        #[doc = "for images rejects the request rather than search text alone."]
        readonly search_content_types: ReadonlyArray<WebSearchContentType> => "searchContentTypes", "Option::is_none";
    }
}

literals! {
    exported named WebSearchContentType {
        Text => "text",
        Image => "image",
    }
}

literals! {
    internal inline NativeImageGenerationToolNameValue {
        ImageGeneration => "image-generation",
    }
}

literals! {
    internal inline NativeImageGenerationToolSizeValue {
        Auto => "auto",
        Value1024x1024 => "1024x1024",
        Value1536x1024 => "1536x1024",
        Value1024x1536 => "1024x1536",
    }
}

literals! {
    internal inline NativeImageGenerationToolQualityValue {
        Auto => "auto",
        Low => "low",
        Medium => "medium",
        High => "high",
    }
}

literals! {
    internal inline NativeImageGenerationToolFormatValue {
        Png => "png",
        Jpeg => "jpeg",
        Webp => "webp",
    }
}

literals! {
    internal inline NativeImageGenerationToolBackgroundValue {
        Auto => "auto",
        Transparent => "transparent",
        Opaque => "opaque",
    }
}

record! {
    #[doc = "Image generation executed inside the provider response."]
    exported named data NativeImageGenerationTool {
        readonly r#type: NativeWebSearchToolTypeValue => "type";
        readonly name: NativeImageGenerationToolNameValue => "name";
        readonly size: NativeImageGenerationToolSizeValue => "size", "Option::is_none";
        readonly quality: NativeImageGenerationToolQualityValue => "quality", "Option::is_none";
        readonly format: NativeImageGenerationToolFormatValue => "format", "Option::is_none";
        readonly background: NativeImageGenerationToolBackgroundValue => "background", "Option::is_none";
        #[doc = "Number of progressive images requested while generation is in flight."]
        readonly partial_images: f64 => "partialImages", "Option::is_none";
    }
}

record! {
    #[doc = "Merge-extensible semantic vocabulary for tools executed by a provider."]
    exported named data NativeToolSchemaMap {
        quoted web_search: NativeWebSearchTool => "web-search";
        quoted image_generation: NativeImageGenerationTool => "image-generation";
    }
}

literals! {
    internal inline NativeToolNameValue {
        WebSearch => "web-search",
        ImageGeneration => "image-generation",
    }
}

alias! {
    exported NativeToolName = NativeToolNameValue as KeyOf<NativeToolSchemaMap>;
}

union! {
    exported named data NativeToolSchema as Index<NativeToolSchemaMap, NativeToolName> {
        WebSearch(Box<NativeWebSearchTool>),
        ImageGeneration(Box<NativeImageGenerationTool>),
    }
}

union! {
    exported named data ModelToolSchema {
        ToolSchema(Box<ToolSchema>),
        NativeToolSchema(Box<NativeToolSchema>),
    }
}

literals! {
    internal inline ToolChoiceAutoValue {
        Auto => "auto",
    }
}

literals! {
    internal inline ToolChoiceNoneValue {
        None => "none",
    }
}

literals! {
    internal inline ToolChoiceRequiredValue {
        Required => "required",
    }
}

literals! {
    internal inline ToolChoiceToolTypeValue {
        Tool => "tool",
    }
}

record! {
    internal inline data ToolChoiceToolShape {
        mutable r#type: ToolChoiceToolTypeValue => "type";
        mutable name: String => "name";
    }
}

record! {
    internal inline data ToolChoiceNativeShape {
        mutable r#type: NativeWebSearchToolTypeValue => "type";
        mutable name: NativeToolName => "name";
    }
}

union! {
    #[doc = "How the model should choose among the supplied tools."]
    #[doc = ""]
    #[doc = "`required` means \"call some tool\"; `{ type: 'tool' }` names exactly one."]
    exported named data ToolChoice {
        Auto(ToolChoiceAutoValue),
        None(ToolChoiceNoneValue),
        Required(ToolChoiceRequiredValue),
        Tool(Box<ToolChoiceToolShape>),
        Native(Box<ToolChoiceNativeShape>),
    }
}

publish_schema! {
    emit {
        comment("How tools are described to a model and how its choice among them is constrained.", "",
            "@module ai-agent-sdk/core/contract/tool");
        item(ToolSchema);
        item(WebSearchLocation);
        item(NativeWebSearchTool);
        item(WebSearchContentType);
        item(NativeImageGenerationTool);
        item(NativeToolSchemaMap);
        item(NativeToolName);
        item(NativeToolSchema);
        item(ModelToolSchema);
    }
}

publish_schema! {
    emit_choice {
        item(ToolChoice);
    }
}
