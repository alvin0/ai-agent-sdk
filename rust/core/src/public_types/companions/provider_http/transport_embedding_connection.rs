use super::super::super::*;
use super::super::provider_http::transport_connection::HttpTransportConnection;

external! { data EmbeddingNormalization => TypeEmbeddingNormalization }
external! { data EmbeddingPurposeHandling => TypeEmbeddingPurposeHandling }

literals! {
    internal inline EmbeddingCatalogModelPurposeHandlingSecond {
        Unsupported => "unsupported",
    }
}

record! {
    #[doc = "One embedding model an HTTP route declares."]
    #[doc = ""]
    #[doc = "Every capability field is optional but one: {@link compatibilityIdentity}. A"]
    #[doc = "vector is only meaningful next to another vector from the same space, and no"]
    #[doc = "amount of matching dimension counts establishes that. Requiring the claim in"]
    #[doc = "the type means a self-hosted \"OpenAI-compatible\" endpoint is a tested profile"]
    #[doc = "someone declared, not an assumption drawn from the endpoint having an"]
    #[doc = "`/embeddings` path (Requirement 15.3)."]
    exported named data EmbeddingCatalogModel {
        #[doc = "Wire model id, passed to the provider verbatim."]
        readonly id: String => "id";
        #[doc = "Selector label; defaults to {@link id}."]
        readonly name: String => "name", "Option::is_none";
        #[doc = "Optional detail distinguishing similar variants."]
        readonly description: String => "description", "Option::is_none";
        #[doc = "Selectable vector widths this route accepts."]
        readonly dimensions: ReadonlyArray<f64> => "dimensions", "Option::is_none";
        #[doc = "Width used when the caller requests none."]
        readonly default_dimensions: f64 => "defaultDimensions", "Option::is_none";
        #[doc = "Per-input token ceiling. Only a declared value may reject an input."]
        readonly max_input_tokens: f64 => "maxInputTokens", "Option::is_none";
        #[doc = "Items accepted in one physical batch."]
        readonly max_batch_items: f64 => "maxBatchItems", "Option::is_none";
        #[doc = "Estimated tokens accepted in one physical batch."]
        readonly max_batch_tokens: f64 => "maxBatchTokens", "Option::is_none";
        #[doc = "Payload bytes accepted in one physical batch."]
        readonly max_batch_bytes: f64 => "maxBatchBytes", "Option::is_none";
        #[doc = "How this route expresses purpose on the wire."]
        #[doc = ""]
        #[doc = "`'unsupported'` is the positive negative claim — the route states it has no"]
        #[doc = "mechanism, which is what OpenAI's embeddings API is — and it is distinct"]
        #[doc = "from omitting the field, which claims nothing. Either way the adapter sends"]
        #[doc = "the text verbatim and never invents an undocumented prefix."]
        readonly purpose_handling:
            Either<
                EmbeddingPurposeHandling,
                EmbeddingCatalogModelPurposeHandlingSecond,
            > => "purposeHandling", "Option::is_none";
        #[doc = "Whether vectors arrive normalized. Never inferred from dimension count."]
        readonly normalization: EmbeddingNormalization => "normalization", "Option::is_none";
        #[doc = "The route's explicit declaration about the embedding space."]
        #[doc = ""]
        #[doc = "Required, including for a self-hosted endpoint. Models sharing a declared"]
        #[doc = "space share this string; a new model generation gets a new one even when the"]
        #[doc = "vector width is unchanged."]
        readonly compatibility_identity: String => "compatibilityIdentity";
    }
}

record! {
    #[doc = "Everything needed to issue ONE embedding request, captured as a single snapshot."]
    #[doc = ""]
    #[doc = "The transport half — endpoint, headers, bounds, cleartext opt-in, retry"]
    #[doc = "policy — is {@link HttpTransportConnection} and is shared with the generation"]
    #[doc = "pipeline verbatim. Both `OpenAI_Embedding_Adapter` and"]
    #[doc = "`Gemini_Embedding_Adapter` are configured through this one shape."]
    exported named host EmbeddingHttpConnection
        extends [HttpTransportConnection]
        flatten [base: HttpTransportConnection] {
        #[doc = "Advisory catalog; requests are never restricted to it."]
        readonly models: ReadonlyArray<EmbeddingCatalogModel> => "models";
    }
}

publish! {
    emit_0
    imports []
    items [
        EmbeddingCatalogModel,
        EmbeddingHttpConnection,
    ]
}

pub mod symbols {
    symbols! {
        TypeEmbeddingNormalization => "EmbeddingNormalization",
        TypeEmbeddingPurposeHandling => "EmbeddingPurposeHandling",
    }
}
