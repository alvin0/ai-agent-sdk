use super::*;

literals! {
    #[doc = "Whether assistant text is interim narration or the terminal answer."]
    exported named AssistantTextPhase {
        Commentary => "commentary",
        FinalAnswer => "final-answer",
    }
}

literals! {
    #[doc = "What a reasoning block carries, as the provider labelled it."]
    #[doc = ""]
    #[doc = "`summary` is provider-written prose meant for display; `content` is the raw"]
    #[doc = "reasoning text. An adapter that cannot tell leaves the field unset, and a"]
    #[doc = "host must then treat the block as neither."]
    exported named ReasoningKind {
        Summary => "summary",
        Content => "content",
    }
}

literals! {
    internal inline TextBlockType {
        Text => "text",
    }
}

record! {
    #[doc = "Plain text visible to the end user."]
    exported named data TextBlock {
        mutable r#type: TextBlockType => "type";
        mutable text: String => "text";
        #[doc = "Provider-supplied or loop-inferred phase for assistant text."]
        mutable phase: AssistantTextPhase => "phase", "Option::is_none";
        #[doc = "Provider-returned citations and other public annotations."]
        mutable annotations: ReadonlyArray<TextAnnotation> => "annotations", "Option::is_none";
    }
}

literals! {
    internal inline UrlCitationAnnotationType {
        UrlCitation => "url-citation",
    }
}

record! {
    exported named data UrlCitationAnnotation {
        mutable r#type: UrlCitationAnnotationType => "type";
        mutable url: String => "url";
        mutable title: String => "title", "Option::is_none";
        mutable start_index: f64 => "startIndex", "Option::is_none";
        mutable end_index: f64 => "endIndex", "Option::is_none";
        #[doc = "Adapter-private citation payload needed for byte-faithful replay."]
        mutable provider_state: Unknown => "providerState", "Option::is_none";
    }
}

record! {
    exported named data TextAnnotationMap {
        quoted url_citation: UrlCitationAnnotation => "url-citation";
    }
}

alias! {
    exported TextAnnotation = UrlCitationAnnotation as Index<TextAnnotationMap, KeyOf<TextAnnotationMap>>;
}

literals! {
    internal inline ReasoningBlockType {
        Reasoning => "reasoning",
    }
}

record! {
    #[doc = "Reasoning / thinking content, kept distinct from visible text."]
    #[doc = ""]
    #[doc = "`providerState` exists for a concrete reason: Anthropic requires a response's"]
    #[doc = "thinking block to be echoed back byte-identically, with its signature, on the"]
    #[doc = "next request of a tool-use loop. Dropping it degrades quality and can be"]
    #[doc = "rejected outright, so the block carries whatever the adapter needs to"]
    #[doc = "reconstruct itself. The value is adapter-private and opaque above that layer."]
    exported named data ReasoningBlock {
        mutable r#type: ReasoningBlockType => "type";
        mutable text: String => "text";
        #[doc = "Summary or raw content, when the provider says which; unset when it does not."]
        mutable kind: ReasoningKind => "kind", "Option::is_none";
        #[doc = "Adapter-private lossless state needed to replay this block on a later request."]
        mutable provider_state: Unknown => "providerState", "Option::is_none";
    }
}

literals! {
    #[doc = "Raster image media types both supported providers accept."]
    exported named ImageMediaType {
        Jpeg => "image/jpeg",
        Png => "image/png",
        Gif => "image/gif",
        Webp => "image/webp",
    }
}

literals! {
    internal inline ImageSourceBase64Kind {
        Base64 => "base64",
    }
}

record! {
    internal inline data ImageSourceBase64 {
        mutable kind: ImageSourceBase64Kind => "kind";
        mutable media_type: ImageMediaType => "mediaType";
        mutable data: String => "data";
    }
}

literals! {
    internal inline ImageSourceUrlKind {
        Url => "url",
    }
}

record! {
    internal inline data ImageSourceUrl {
        mutable kind: ImageSourceUrlKind => "kind";
        mutable url: String => "url";
    }
}

literals! {
    internal inline ImageSourceFileKind {
        File => "file",
    }
}

record! {
    internal inline data ImageSourceFile {
        mutable kind: ImageSourceFileKind => "kind";
        mutable file_id: String => "fileId";
    }
}

union! {
    #[doc = "Where an image's bytes come from."]
    #[doc = ""]
    #[doc = "Inline rather than a handle into a durable attachment store, because an SDK"]
    #[doc = "cannot assume its host has one. A consumer that does have durable storage"]
    #[doc = "resolves its own reference into one of these before building the request."]
    exported named data ImageSource {
        Base64(ImageSourceBase64),
        Url(ImageSourceUrl),
        File(ImageSourceFile),
    }
}

literals! {
    exported named ImageDetail {
        Auto => "auto",
        Low => "low",
        High => "high",
        Original => "original",
    }
}

literals! {
    internal inline ImageBlockType {
        Image => "image",
    }
}

record! {
    #[doc = "An image, valid in user content and echoed in assistant content."]
    exported named data ImageBlock {
        mutable r#type: ImageBlockType => "type";
        mutable source: ImageSource => "source";
        mutable detail: ImageDetail => "detail", "Option::is_none";
    }
}

literals! {
    #[doc = "Document media types every supported provider accepts as a first-class file."]
    #[doc = ""]
    #[doc = "PDF only, deliberately. All three provider families document PDF as a native"]
    #[doc = "vision-backed input; the other types each provider accepts are different per"]
    #[doc = "provider, and admitting them here would let a request typecheck against a"]
    #[doc = "provider that rejects it. A caller with a DOCX extracts text and sends text."]
    exported named DocumentMediaType {
        Pdf => "application/pdf",
    }
}

literals! {
    internal inline DocumentSourceBase64Kind {
        Base64 => "base64",
    }
}

record! {
    internal inline data DocumentSourceBase64 {
        mutable kind: DocumentSourceBase64Kind => "kind";
        mutable media_type: DocumentMediaType => "mediaType";
        mutable data: String => "data";
    }
}

literals! {
    internal inline DocumentSourceUrlKind {
        Url => "url",
    }
}

record! {
    internal inline data DocumentSourceUrl {
        mutable kind: DocumentSourceUrlKind => "kind";
        mutable url: String => "url";
    }
}

literals! {
    internal inline DocumentSourceFileKind {
        File => "file",
    }
}

record! {
    internal inline data DocumentSourceFile {
        mutable kind: DocumentSourceFileKind => "kind";
        mutable file_id: String => "fileId";
    }
}

union! {
    #[doc = "Where a document's bytes come from."]
    #[doc = ""]
    #[doc = "Identical variants to {@link ImageSource}, and not by coincidence: OpenAI"]
    #[doc = "Responses (`input_file`), Anthropic Messages (`document`), and Gemini"]
    #[doc = "Interactions (`document`) each accept inline base64, a remote URL, and a"]
    #[doc = "provider-side uploaded file id."]
    exported named data DocumentSource {
        Base64(DocumentSourceBase64),
        Url(DocumentSourceUrl),
        File(DocumentSourceFile),
    }
}

literals! {
    internal inline DocumentBlockType {
        Document => "document",
    }
}

record! {
    #[doc = "A document (PDF), valid in user content and echoed in assistant content."]
    #[doc = ""]
    #[doc = "Providers read a PDF with vision, not plain text extraction: each page is"]
    #[doc = "rasterized alongside its extracted text, so charts and tables survive. That is"]
    #[doc = "also why a document is its own block rather than sugar over {@link ImageBlock}"]
    #[doc = "— the provider owns the page splitting, and doing it here would lose the text"]
    #[doc = "layer."]
    exported named data DocumentBlock {
        mutable r#type: DocumentBlockType => "type";
        mutable source: DocumentSource => "source";
        #[doc = "Display file name."]
        #[doc = ""]
        #[doc = "Required on the wire by OpenAI for inline base64, which infers the type from"]
        #[doc = "the extension. Adapters substitute a neutral default when it is absent, so"]
        #[doc = "setting it is optional here but always worth doing."]
        mutable filename: String => "filename", "Option::is_none";
        #[doc = "Short human title for the document, when the provider surfaces one."]
        mutable title: String => "title", "Option::is_none";
        #[doc = "Page count, when the caller knows it."]
        #[doc = ""]
        #[doc = "LOCAL metadata: no provider accepts it on the wire, and no adapter sends it."]
        #[doc = "It exists because providers bill a PDF per page, so this is the one fact that"]
        #[doc = "lets the context estimator cost a document accurately instead of assuming."]
        #[doc = "Absent it, the estimator falls back to a documented assumption."]
        mutable pages: f64 => "pages", "Option::is_none";
        #[doc = "Extra context about the document, passed through where supported."]
        mutable context: String => "context", "Option::is_none";
        #[doc = "Ask the provider to emit verifiable citations into this document."]
        #[doc = ""]
        #[doc = "Honored only by providers with a native citation feature; ignored elsewhere"]
        #[doc = "rather than emulated, because a fabricated page reference is worse than none."]
        mutable citations: bool => "citations", "Option::is_none";
    }
}

literals! {
    internal inline NativeToolCallBlockType {
        NativeToolCall => "native-tool-call",
    }
}

record! {
    #[doc = "A tool the provider ran internally, such as web search or image generation."]
    exported named data NativeToolCallBlock {
        mutable r#type: NativeToolCallBlockType => "type";
        #[doc = "Provider item id, used for replay and GUI correlation."]
        mutable id: String => "id";
        #[doc = "Neutral tool name (`web-search`, `image-generation`, or an extension)."]
        mutable name: String => "name";
        mutable status: String => "status", "Option::is_none";
        mutable arguments: JsonValue => "arguments", "Option::is_none";
        #[doc = "Public result content, including generated images."]
        mutable content: Vec<ContentBlock> => "content";
        #[doc = "Adapter-private item needed for stateless replay."]
        mutable provider_state: Unknown => "providerState", "Option::is_none";
    }
}

literals! {
    internal inline ToolCallBlockType {
        ToolCall => "tool-call",
    }
}
