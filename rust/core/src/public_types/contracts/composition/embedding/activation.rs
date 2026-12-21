//! Core contract schema for `composition/embedding/activation.ts`.

use crate::public_types::contracts::composition::embedding::plugin_types::EmbeddingProviderRegistrar;
use crate::public_types::contracts::composition::embedding::preflight::CapturedEmbeddingProvider;
use crate::public_types::contracts::composition::provider::activation::ProviderActivationDeadlines;
use crate::public_types::contracts::composition::provider::types::CapturedProvider;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(host ModelRegistry => "ModelRegistry");
schema_ref!(host EmbeddingRegistry => "EmbeddingRegistry");

record! {
    exported named host RuntimeEmbeddingProviderRegistrar extends [EmbeddingProviderRegistrar] flatten [base:
        EmbeddingProviderRegistrar] {
        readonly logger: SdkLogger => "logger";
    }
}

record! {
    exported named host RuntimeProviderActivationInput {
        readonly registry: ModelRegistry => "registry";
        readonly embedding_registry: EmbeddingRegistry => "embeddingRegistry";
        readonly providers: ReadonlyArray<CapturedProvider> => "providers";
        readonly embedding_providers: ReadonlyArray<CapturedEmbeddingProvider> => "embeddingProviders";
        readonly logger: SdkLogger => "logger";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly deadlines: ProviderActivationDeadlines => "deadlines", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ModelRegistry]] from "../../runtime/registry.ts");
        section();
        binding([type ProviderActivationDeadlines] ",");
        binding([type ProviderRegistration] ",");
        binding([type SharedProviderActivation] "");
        section();
        link(type_only [[CapturedProvider]] from "../provider/types.ts");
        link(type_only [[CapturedEmbeddingProvider]] from "./preflight.ts");
        link(type_only [[EmbeddingProviderRegistrar]] from "./plugin-types.ts");
        link(type_only [[EmbeddingRegistry]] from "./registry.ts");
        item(RuntimeEmbeddingProviderRegistrar);
        section();
        item(RuntimeProviderActivationInput);
    }
}
