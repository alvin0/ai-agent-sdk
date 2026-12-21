//! Core contract schema for `embedding/handle.ts`.

use crate::public_types::contracts::embedding::profile::EmbeddingSpaceId;
use crate::public_types::contracts::embedding::request::EmbeddingContentPart;
use crate::public_types::contracts::embedding::request::EmbeddingTruncation;
use crate::public_types::contracts::embedding::result::EmbeddingManyResult;
use crate::public_types::contracts::embedding::result::EmbeddingResult;
use crate::public_types::*;
schema_ref!(host ResolvedEmbeddingBatchLimits => "ResolvedEmbeddingBatchLimits");
schema_ref!(data EmbeddingPurpose [EmbeddingPurpose] => "EmbeddingPurpose");

record! {
    #[doc = "One cached vector, stored with the space identity it was produced in."]
    exported named data EmbeddingCacheEntry {
        readonly values: ReadonlyArray<f64> => "values";
        #[doc = "`Space_Id` at the time of writing. A read whose space does not match the"]
        #[doc = "current `PreparedEmbeddingCall` is discarded rather than trusted."]
        readonly space: EmbeddingSpaceId => "space";
    }
}

union! {
    internal inline data EmbeddingCacheStoreGetResultPromiseValueUnion {
        EmbeddingCacheEntry(Box<EmbeddingCacheEntry>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host EmbeddingCacheStoreGetResultUnion {
        Promise(Promise<EmbeddingCacheStoreGetResultPromiseValueUnion>),
        EmbeddingCacheEntry(Box<EmbeddingCacheEntry>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host EmbeddingCacheStoreSetResultUnion {
        Promise(Promise<Void>),
        Void(Void),
    }
}

record! {
    #[doc = "Caller-supplied cache backing. Sync or async implementations are both"]
    #[doc = "accepted so an in-process `Map` needs no promise ceremony."]
    exported named host EmbeddingCacheStore {
        method get: JsFn<(Arg<symbols::Key, String>,), EmbeddingCacheStoreGetResultUnion> => "get";
        method set: JsFn<(Arg<symbols::Key, String>, Arg<symbols::Entry, EmbeddingCacheEntry>,),
            EmbeddingCacheStoreSetResultUnion> => "set";
    }
}

record! {
    #[doc = "Opt-in embedding cache. Disabled unless supplied."]
    exported named host EmbeddingCacheOptions {
        readonly store: EmbeddingCacheStore => "store";
        #[doc = "REQUIRED security scope, no default (DD-8). It is the first component of"]
        #[doc = "every cache key, so a missing scope is a configuration error rather than"]
        #[doc = "something the runtime silently fills in."]
        readonly scope: String => "scope";
    }
}

record! {
    #[doc = "Configuration of one `EmbeddingModelHandle`."]
    exported named host EmbeddingModelOptions {
        #[doc = "Provider route key that must own an `Embedding_Adapter`."]
        readonly provider: String => "provider";
        readonly model: String => "model";
        #[doc = "Requested dimensions; absent means the model default."]
        readonly dimensions: f64 => "dimensions", "Option::is_none";
        #[doc = "SDK default is `'reject'`, even where the provider default is to cut."]
        readonly truncation: EmbeddingTruncation => "truncation", "Option::is_none";
        #[doc = "Expected `Space_Id`; an incompatible resolution rejects the call."]
        readonly expected_space: EmbeddingSpaceId => "expectedSpace", "Option::is_none";
        #[doc = "Upper bound on in-flight `Physical_Batch`es of one `Logical_Call`."]
        readonly concurrency: f64 => "concurrency", "Option::is_none";
        readonly batch_limits: Partial<ResolvedEmbeddingBatchLimits> => "batchLimits", "Option::is_none";
        readonly cache: EmbeddingCacheOptions => "cache", "Option::is_none";
    }
}

union! {
    internal inline data EmbedOneInputValueUnion {
        String(String),
        TypeOperator(ReadonlyArray<EmbeddingContentPart>),
    }
}

record! {
    #[doc = "Input of {@link EmbeddingModelHandle.embed}: exactly one object to embed."]
    exported named host EmbedOneInput {
        readonly value: EmbedOneInputValueUnion => "value";
        readonly purpose: EmbeddingPurpose => "purpose";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly expected_space: EmbeddingSpaceId => "expectedSpace", "Option::is_none";
    }
}

union! {
    internal inline data EmbedManyInputValuesItemUnion {
        String(String),
        TypeOperator(ReadonlyArray<EmbeddingContentPart>),
    }
}

record! {
    #[doc = "Input of {@link EmbeddingModelHandle.embedMany}; output follows this order."]
    exported named host EmbedManyInput {
        readonly values: ReadonlyArray<Group<EmbedManyInputValuesItemUnion>> => "values";
        readonly purpose: EmbeddingPurpose => "purpose";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly expected_space: EmbeddingSpaceId => "expectedSpace", "Option::is_none";
    }
}

record! {
    #[doc = "What `runtime.embeddingModel()` hands back."]
    #[doc = ""]
    #[doc = "Both methods are one `Logical_Call` each: batching, retry, concurrency and"]
    #[doc = "order restoration happen behind them and are never the caller's concern."]
    exported named host EmbeddingModelHandle {
        method embed: JsFn<(Arg<symbols::Input, EmbedOneInput>,), Promise<EmbeddingResult>> => "embed";
        method embed_many: JsFn<(Arg<symbols::Input, EmbedManyInput>,), Promise<EmbeddingManyResult>> => "embedMany";
    }
}

publish_schema! {
    emit {
        comment("Public runtime surface of `Embedding_Runtime`, declared as TYPES ONLY.", "",
            "`AgentRuntime.embeddingModel()` lives at the root entry point, so its option",
            "and handle shapes must be nameable without importing anything from",
            "`composition/`. Nothing in this file has a value-level dependency: it is a",
            "pure declaration boundary, which is what keeps the one-way dependency of",
            "Requirements 1.6 and 19.6 true by construction.", "",
            "Ownership note on the cache option (DD-8): `EmbeddingCacheOptions` reads most",
            "naturally next to `embeddingCacheKey()` in `composition/embedding/cache.ts`,",
            "but `EmbeddingModelOptions.cache` needs the type here — and `embedding/`",
            "importing `composition/` is the exact reversed dependency the design forbids.",
            "So the option shape is declared here, and the cache implementation in",
            "`composition/embedding/cache.ts` CONSUMES it rather than redeclaring it.",
            "`scope` is REQUIRED with no default: there is no safe default answer to",
            "\"may two tenants share a cache entry\".", "",
            "`batchLimits` takes its element type from `embedding/limits.ts` for the same",
            "reason — batch bounds are contract data, not a composition detail (DD-12).", "",
            "@module ai-agent-sdk/core/embedding/handle");
        link(type_only [[ResolvedEmbeddingBatchLimits]] from "./limits.ts");
        link(type_only [[EmbeddingSpaceId]] from "./profile.ts");
        link(type_only [[EmbeddingPurpose]] from "./purpose.ts");
        link(type_only [[EmbeddingContentPart], [EmbeddingTruncation]] from "./request.ts");
        link(type_only [[EmbeddingManyResult], [EmbeddingResult]] from "./result.ts");
        item(EmbeddingCacheEntry);
        item(EmbeddingCacheStore);
        item(EmbeddingCacheOptions);
        item(EmbeddingModelOptions);
        item(EmbedOneInput);
        item(EmbedManyInput);
        item(EmbeddingModelHandle);
    }
}
