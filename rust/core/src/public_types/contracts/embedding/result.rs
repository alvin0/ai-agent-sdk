//! Core contract schema for `embedding/result.ts`.

use crate::public_types::contracts::embedding::profile::EmbeddingProfile;
use crate::public_types::contracts::embedding::profile::EmbeddingSpaceId;
use crate::public_types::contracts::embedding::usage::EmbeddingUsageReport;
use crate::public_types::contracts::observation::usage::UsageCounters;
use crate::public_types::*;

record! {
    #[doc = "One vector, mapped back to the input it belongs to."]
    exported named data EmbeddingVector {
        #[doc = "MUST match the `index` of an item in the request."]
        readonly index: f64 => "index";
        #[doc = "The values exactly as the provider returned them, apart from a post-processing"]
        #[doc = "step recorded in {@link EmbeddingProfile}. Never sliced or padded."]
        readonly values: ReadonlyArray<f64> => "values";
        #[doc = "Provider reported this input was cut; only valid when `truncation === 'allow'`."]
        readonly truncated: bool => "truncated", "Option::is_none";
    }
}

record! {
    #[doc = "What one `Provider_Attempt` produced for one `Physical_Batch`."]
    exported named data EmbeddingBatchResult {
        readonly vectors: ReadonlyArray<EmbeddingVector> => "vectors";
        #[doc = "Raw provider evidence. The runtime does NOT infer 0 when this is absent."]
        readonly usage: UsageCounters => "usage", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        readonly warnings: ReadonlyArray<EmbeddingWarning> => "warnings", "Option::is_none";
    }
}

literals! {
    internal inline EmbeddingWarningCodeValue {
        InputTruncated => "input-truncated",
        UsageUnreported => "usage-unreported",
        UsageMalformed => "usage-malformed",
    }
}

record! {
    #[doc = "A fact worth surfacing that is not a failure."]
    exported named data EmbeddingWarning {
        readonly code: EmbeddingWarningCodeValue => "code";
        #[doc = "Affected input indexes, in `Logical_Call` numbering."]
        readonly item_indexes: ReadonlyArray<f64> => "itemIndexes", "Option::is_none";
        readonly message: String => "message";
    }
}

record! {
    #[doc = "What `embed()` returns for one input."]
    exported named data EmbeddingResult {
        readonly embedding: ReadonlyArray<f64> => "embedding";
        readonly space: EmbeddingSpaceId => "space";
        readonly profile: EmbeddingProfile => "profile";
        readonly usage: EmbeddingUsageReport => "usage";
        readonly warnings: ReadonlyArray<EmbeddingWarning> => "warnings";
    }
}

record! {
    #[doc = "What `embedMany()` returns; `embeddings` follows input order."]
    exported named data EmbeddingManyResult {
        readonly embeddings: ReadonlyArray<Group<ReadonlyArray<f64>>> => "embeddings";
        readonly space: EmbeddingSpaceId => "space";
        readonly profile: EmbeddingProfile => "profile";
        readonly usage: EmbeddingUsageReport => "usage";
        readonly warnings: ReadonlyArray<EmbeddingWarning> => "warnings";
    }
}

publish_schema! {
    emit {
        comment("Result shapes for embedding batches and logical calls.", "",
            "No type here references `StreamChunk`, messages, tool calls or text deltas:",
            "embedding is a separate capability, not a projection of generation.", "",
            "@module ai-agent-sdk/core/embedding/result");
        link(type_only [[UsageCounters]] from "../observation/usage.ts");
        link(type_only [[EmbeddingProfile], [EmbeddingSpaceId]] from "./profile.ts");
        link(type_only [[EmbeddingUsageReport]] from "./usage.ts");
        item(EmbeddingVector);
        item(EmbeddingBatchResult);
        item(EmbeddingWarning);
        item(EmbeddingResult);
        item(EmbeddingManyResult);
    }
}
