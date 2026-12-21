//! Core contract schema for `composition/embedding/preflight.ts`.

surface_use!(crate::public_types::contracts::composition::common::errors::RuntimeConstructionAggregateEntry);
use crate::public_types::contracts::composition::common::errors::RuntimeConstructionFailureCode;
use crate::public_types::contracts::composition::embedding::plugin_types::ComposableEmbeddingProviderPlugin;
use crate::public_types::contracts::composition::provider::types::ProviderMetadata;
use crate::public_types::*;
schema_ref!(data ProviderIdentityPlan [ProviderIdentityPlan] => "ProviderIdentityPlan");

literals! {
    internal inline ProviderPreflightFailureCodeArgument2Value {
        CAPABILITYKINDMISMATCH => "CAPABILITY_KIND_MISMATCH",
        CAPABILITYAPIUNSUPPORTED => "CAPABILITY_API_UNSUPPORTED",
        PROVIDERROUTECONFLICT => "PROVIDER_ROUTE_CONFLICT",
        PROVIDEROPERATIONCONFLICT => "PROVIDER_OPERATION_CONFLICT",
        CAPABILITYIDCONFLICT => "CAPABILITY_ID_CONFLICT",
        CAPABILITYSTARTUPFAILED => "CAPABILITY_STARTUP_FAILED",
    }
}

record! {
    exported named data ProviderPreflightFailure extends [RuntimeConstructionAggregateEntry] {
        readonly index: f64 => "index";
        readonly code: Extract<RuntimeConstructionFailureCode, ProviderPreflightFailureCodeArgument2Value> => "code";
        readonly plugin_id: String => "pluginId", "Option::is_none";
        readonly conflicts_with_index: f64 => "conflictsWithIndex", "Option::is_none";
    }
}

record! {
    exported named data EmbeddingIdentityPlan {
        readonly providers: ReadonlyArray<ProviderMetadata> => "providers";
    }
}

literals! {
    internal inline CapturedEmbeddingProviderSetupKeyValue {
        Setup => "setup",
    }
}

record! {
    exported named host CapturedEmbeddingProvider extends [ProviderMetadata] flatten [base: ProviderMetadata] {
        readonly setup: Index<ComposableEmbeddingProviderPlugin, CapturedEmbeddingProviderSetupKeyValue> => "setup";
    }
}

record! {
    exported named data RuntimeProviderPlan {
        readonly generation: ProviderIdentityPlan => "generation";
        readonly embedding: EmbeddingIdentityPlan => "embedding";
    }
}

publish_schema! {
    emit {
        link(mixed [[type RuntimeConstructionAggregateEntry], [type RuntimeConstructionFailureCode]] from
            "../common/errors.ts");
        link(mixed [[type ProviderIdentityPlan]] from "../provider/preflight.ts");
        link(type_only [[ProviderMetadata]] from "../provider/types.ts");
        link(type_only [[ComposableEmbeddingProviderPlugin]] from "./plugin-types.ts");
        item(ProviderPreflightFailure);
        item(EmbeddingIdentityPlan);
        item(CapturedEmbeddingProvider);
        item(RuntimeProviderPlan);
    }
}
