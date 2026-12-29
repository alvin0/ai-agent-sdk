//! Core contract schema for `internal/rust-runtime/embedding-policy.ts`.

use crate::public_types::contracts::embedding::usage::EmbeddingUsageReport;
use crate::public_types::*;
schema_ref!(host Float64Array => "Float64Array");
schema_ref!(host Uint32Array => "Uint32Array");
schema_ref!(host Uint16Array => "Uint16Array");
projected_ref!(ByteArray => "Uint8Array" = Vec<u8>);

record! {
    exported named data EmbeddingBatchCredit {
        readonly items: f64 => "items";
        readonly tokens: f64 => "tokens";
        readonly bytes: f64 => "bytes";
    }
}

record! {
    exported named host EmbeddingBatchPlanner {
        method offer: JsFn<(Arg<symbols::Tokens, f64>, Arg<symbols::Bytes, f64>,), bool> => "offer";
        method totals: JsFn<(Arg<symbols::Closed, bool>,), Float64Array> => "totals";
        method offer_with_credit: JsFn<(Arg<symbols::Credit, EmbeddingBatchCredit>, Arg<symbols::NextTokens,
            f64>, Arg<symbols::NextBytes, f64>,), Float64Array> => "offerWithCredit", "Option::is_none";
        method finish_credit: JsFn<(Arg<symbols::Credit, EmbeddingBatchCredit>,), Float64Array> =>
            "finishCredit", "Option::is_none";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingActivation {
        method can_setup: JsFn<(), bool> => "canSetup";
        method can_dispose: JsFn<(), bool> => "canDispose";
        method seal: JsFn<(), Void> => "seal";
        method commit: JsFn<(), Void> => "commit";
        method begin_cleanup: JsFn<(), f64> => "beginCleanup";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingHandleCache {
        method touch: JsFn<(Arg<symbols::Id, f64>,), f64> => "touch";
        method clear: JsFn<(), Void> => "clear";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingTopology {
        method resolve: JsFn<(Arg<symbols::Route, f64>, Arg<symbols::Model, f64>,), f64> => "resolve";
        method conflict: JsFn<(Arg<symbols::Route, f64>, Arg<symbols::Owner, f64>, Arg<symbols::Models,
            Uint32Array>,), f64> => "conflict";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingLimiter {
        method step: JsFn<(Arg<symbols::Phase, f64>, Arg<symbols::Observed, bool>,), bool> => "step";
        method dispatch: JsFn<(Arg<symbols::Aborted, bool>,), f64> => "dispatch";
        method finish: JsFn<(), f64> => "finish";
        readonly started: f64 => "started";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    internal inline host EmbeddingPolicyBindingsEmbeddingCompositionStateResultShape {
        method apply: JsFn<(Arg<symbols::Operation, String>, Arg<symbols::Input, String>,), String> => "apply";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

union! {
    internal inline host EmbeddingPolicyBindingsEmbeddingProviderClaimsResultClaimResultUnion {
        Uint32Array(Box<Uint32Array>),
        Null(Null),
        Undefined(Undefined),
    }
}

record! {
    internal inline host EmbeddingPolicyBindingsEmbeddingProviderClaimsResultShape {
        method claim: JsFn<(Arg<symbols::Embedding, bool>, Arg<symbols::Index, f64>, Arg<symbols::Packet,
            Uint16Array>,), EmbeddingPolicyBindingsEmbeddingProviderClaimsResultClaimResultUnion> => "claim";
        method has_default: JsFn<(Arg<symbols::Provider, Uint16Array>,), bool> => "hasDefault";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

union! {
    internal inline data EmbeddingPolicyBindingsEmbeddingRequestCapabilitiesRequestedUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data EmbeddingPolicyBindingsEmbeddingCacheKeyResultUnion {
        String(String),
        Null(Null),
        Undefined(Undefined),
    }
}

union! {
    internal inline data EmbeddingPolicyBindingsEmbeddingInvalidValueResultUnion {
        Number(f64),
        Null(Null),
        Undefined(Undefined),
    }
}

union! {
    internal inline data EmbeddingPolicyBindingsEmbeddingWidthMismatchResultUnion {
        Number(f64),
        Null(Null),
        Undefined(Undefined),
    }
}

union! {
    internal inline host EmbeddingWords {
        Text(String),
        Numbers(Box<Float64Array>),
        Sizes(Box<Uint32Array>),
    }
}

record! {
    internal inline host EmbeddingFlowShape {
        method recover: JsFn<(Arg<symbols::Packet, String>,), String> => "recover";
        method skip: JsFn<(Arg<symbols::Id, f64>,), String> => "skip";
        method check: JsFn<(Arg<symbols::Words, EmbeddingWords>,), String> => "check";
        method packed: JsFn<(), bool> => "packed", "Option::is_none";
        method start: JsFn<(Arg<symbols::Packet, String>, Arg<symbols::Bytes, EmbeddingWords>,), String> => "start";
        method poll: JsFn<(Arg<symbols::Aborted, bool>,), String> => "poll";
        method lengths: JsFn<(Arg<symbols::Words, EmbeddingWords>,), String> => "lengths";
        method measured: JsFn<(Arg<symbols::Words, EmbeddingWords>,), String> => "measured";
        method read: JsFn<(Arg<symbols::Packet, String>, Arg<symbols::Words, EmbeddingWords>,), String> => "read";
        method sent: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Words, EmbeddingWords>,), String> => "sent";
        method failed: JsFn<(Arg<symbols::Id, f64>,
            Arg<symbols::Code, String>, Arg<symbols::Words, EmbeddingWords>,), String> => "failed";
        method fault: JsFn<(OptArg<symbols::Id, f64>,), String> => "fault";
        method drawn: JsFn<(Arg<symbols::Id, f64>, Arg<symbols::Value, f64>,), String> => "drawn";
        method waited: JsFn<(Arg<symbols::Id, f64>,
            Arg<symbols::Value, f64>, Arg<symbols::Aborted, bool>,), String> => "waited";
        method written: JsFn<(Arg<symbols::Id, f64>,), String> => "written";
        method usage: JsFn<(Arg<symbols::Words, EmbeddingWords>,), String> => "usage";
        method free: JsFn<(), Void> => "free", "Option::is_none";
    }
}

record! {
    exported named host EmbeddingPolicyBindings {
        readonly embedding_flow: Constructor<(), EmbeddingFlowShape> => "EmbeddingFlow";
        readonly embedding_composition_state: Constructor<(Arg<symbols::Capacity, f64>,),
            EmbeddingPolicyBindingsEmbeddingCompositionStateResultShape> => "EmbeddingCompositionState";
        readonly embedding_batch_planner: Constructor<(Arg<symbols::MaxItems, f64>, Arg<symbols::MaxTokens,
            f64>, Arg<symbols::MaxBytes, f64>,), EmbeddingBatchPlanner> => "EmbeddingBatchPlanner";
        readonly embedding_provider_claims: Constructor<(),
            EmbeddingPolicyBindingsEmbeddingProviderClaimsResultShape> => "EmbeddingProviderClaims";
        readonly embedding_activation: Constructor<(), EmbeddingActivation> => "EmbeddingActivation";
        readonly embedding_handle_cache: Constructor<(Arg<symbols::Capacity, f64>,), EmbeddingHandleCache> =>
            "EmbeddingHandleCache";
        readonly embedding_topology: Constructor<(Arg<symbols::Words, Uint32Array>,), EmbeddingTopology> =>
            "EmbeddingTopology";
        readonly embedding_limiter: Constructor<(), EmbeddingLimiter> => "EmbeddingLimiter";
        method embedding_request_capabilities: JsFn<(Arg<symbols::Requested,
            EmbeddingPolicyBindingsEmbeddingRequestCapabilitiesRequestedUnion>, Arg<symbols::Read,
            JsFn<(Arg<symbols::Fact, f64>,), bool>>,), f64> => "embeddingRequestCapabilities";
        method embedding_positive_integer: JsFn<(Arg<symbols::Value, f64>,), bool> => "embeddingPositiveInteger";
        method embedding_token_limit: JsFn<(Arg<symbols::Limit, f64>,), bool> => "embeddingTokenLimit";
        method embedding_cache_key: JsFn<(Arg<symbols::Fields, Uint16Array>,),
            EmbeddingPolicyBindingsEmbeddingCacheKeyResultUnion> => "embeddingCacheKey";
        method embedding_space_matches: JsFn<(Arg<symbols::Actual, Uint16Array>, Arg<symbols::Expected,
            Uint16Array>,), bool> => "embeddingSpaceMatches", "Option::is_none";
        method embedding_space_matches_text: JsFn<(Arg<symbols::Actual, String>, Arg<symbols::Expected,
            String>,), bool> => "embeddingSpaceMatchesText", "Option::is_none";
        method embedding_cache_extent: JsFn<(Arg<symbols::Length, f64>, OptArg<symbols::Dimensions, f64>,),
            bool> => "embeddingCacheExtent";
        method embedding_valid_purpose: JsFn<(Arg<symbols::Purpose, String>,), bool> => "embeddingValidPurpose";
        method embedding_provider_operation: JsFn<(Arg<symbols::Kind, String>,), f64> => "embeddingProviderOperation";
        method embedding_input_fault: JsFn<(Arg<symbols::Values, ByteArray>,), String> => "embeddingInputFault";
        method embedding_vector_indexes: JsFn<(Arg<symbols::Expected, Float64Array>, Arg<symbols::Actual,
            Float64Array>,), bool> => "embeddingVectorIndexes";
        method embedding_invalid_value: JsFn<(Arg<symbols::Values, Float64Array>,),
            EmbeddingPolicyBindingsEmbeddingInvalidValueResultUnion> => "embeddingInvalidValue";
        method embedding_width_mismatch: JsFn<(Arg<symbols::Widths, Float64Array>, Arg<symbols::Expected,
            f64>,), EmbeddingPolicyBindingsEmbeddingWidthMismatchResultUnion> => "embeddingWidthMismatch";
        method embedding_vector_policy: JsFn<(), ByteArray> => "embeddingVectorPolicy";
        method embedding_vector_number_matches: JsFn<(Arg<symbols::Value, f64>, OptArg<symbols::Expected,
            f64>,), bool> => "embeddingVectorNumberMatches";
    }
}

// Private packets exchanged by embedding/task/{planner,assembly} and the
// attempt ledger. Cached runs are [length, offset]. Fresh runs also identify their batch.
union! {
    internal inline data TokenEstimate {
        Count(f64),
        Special(String),
    }
}
record! {
    exported named data EmbeddingBatchPacket {
        readonly batch_index: f64 => "batchIndex";
        readonly start: f64 => "start";
        readonly end: f64 => "end";
        readonly bytes: f64 => "bytes";
        readonly estimated_tokens: TokenEstimate => "estimatedTokens";
    }
}
union! {
    internal inline data VectorRun {
        Cached(Tuple<(f64, f64), true>),
        Fresh(Tuple<(f64, f64, f64), true>),
    }
}
record! {
    internal inline data UsageWarning {
        readonly batch: f64 => "batch";
        readonly code: f64 => "code";
    }
}
record! {
    exported named data EmbeddingOutputPacket {
        readonly runs: ReadonlyArray<VectorRun> => "runs";
        readonly batches: ReadonlyArray<f64> => "batches";
        readonly usage: EmbeddingUsageReport => "usage";
        readonly usage_warnings: ReadonlyArray<UsageWarning> => "usageWarnings";
    }
}
record! {
    exported named data EmbeddingTaskFault {
        readonly code: String => "code", "Option::is_none";
        readonly message: String => "message";
        readonly item_indexes: Vec<f64> => "itemIndexes", "Option::is_none";
        readonly embedding_fault: String => "embeddingFault", "Option::is_none";
    }
}
publish_schema! {
    emit {
        link(type_only [[EmbeddingUsageReport]] from "../../embedding/usage.ts");
        item(EmbeddingBatchPacket);
        item(EmbeddingOutputPacket);
        item(EmbeddingTaskFault);
        item(EmbeddingBatchCredit);
        item(EmbeddingBatchPlanner);
        item(EmbeddingActivation);
        item(EmbeddingHandleCache);
        item(EmbeddingTopology);
        item(EmbeddingLimiter);
        item(EmbeddingPolicyBindings);
    }
}
