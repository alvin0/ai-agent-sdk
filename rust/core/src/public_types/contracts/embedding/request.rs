//! Core contract schema for `embedding/request.ts`.

use crate::public_types::*;
schema_ref!(data EmbeddingPurpose [EmbeddingPurpose] => "EmbeddingPurpose");

literals! {
    internal inline EmbeddingContentPartTextTypeValue {
        Text => "text",
    }
}

record! {
    internal inline data EmbeddingContentPartTextShape {
        readonly r#type: EmbeddingContentPartTextTypeValue => "type";
        readonly text: String => "text";
    }
}

union! {
    #[doc = "One component of a single object to embed."]
    #[doc = ""]
    #[doc = "v1 scope is text only; the union exists so multimodal parts can be added later"]
    #[doc = "without changing the surrounding contract."]
    exported named data EmbeddingContentPart {
        Text(Box<EmbeddingContentPartTextShape>),
    }
}

record! {
    #[doc = "One object embedded independently of the others in the same call."]
    exported named data EmbeddingItem {
        #[doc = "Index within the `Logical_Call`, NOT the index within the `Physical_Batch`."]
        #[doc = ""]
        #[doc = "Result order is restored from this value, so it survives batching, retries and"]
        #[doc = "out-of-order settlement."]
        readonly index: f64 => "index";
        #[doc = "Components of the SAME object; a provider returns exactly one vector per item."]
        readonly content_parts: ReadonlyArray<EmbeddingContentPart> => "contentParts";
    }
}

literals! {
    #[doc = "Whether the caller accepts provider-side input truncation."]
    #[doc = ""]
    #[doc = "`'reject'` means an over-length input is a structured error, not data to cut."]
    exported named EmbeddingTruncation {
        Reject => "reject",
        Allow => "allow",
    }
}

record! {
    #[doc = "Exactly one physical embedding request handed to an adapter."]
    exported named host EmbeddingBatchRequest {
        #[doc = "Provider route key that owns this call."]
        readonly provider: String => "provider";
        #[doc = "Model id as passed by the caller."]
        readonly model: String => "model";
        readonly purpose: EmbeddingPurpose => "purpose";
        readonly items: ReadonlyArray<EmbeddingItem> => "items";
        #[doc = "Requested dimensions; absent means the model default."]
        readonly dimensions: f64 => "dimensions", "Option::is_none";
        #[doc = "Resolved from the caller, defaulting to {@link DEFAULT_EMBEDDING_TRUNCATION}."]
        readonly truncation: EmbeddingTruncation => "truncation";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Request shapes for one physical embedding batch.", "", "@module ai-agent-sdk/core/embedding/request");
        link(type_only [[EmbeddingPurpose]] from "./purpose.ts");
        item(EmbeddingContentPart);
        item(EmbeddingItem);
        item(EmbeddingTruncation);
    }
}

publish_schema! {
    emit_batch {
        item(EmbeddingBatchRequest);
    }
}
