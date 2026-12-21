//! Core contract schema for `composition/startup.ts`.

use crate::public_types::contracts::composition::provider::activation::ProviderRegistration;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(host ModelRegistry => "ModelRegistry");
schema_ref!(host RuntimeResources => "RuntimeResources");
schema_ref!(host EmbeddingRegistry => "EmbeddingRegistry");
schema_ref!(host RuntimeExporters => "RuntimeExporters");

record! {
    exported named host CapabilityStartupOptions {
        readonly startup_timeout_ms: f64 => "startupTimeoutMs";
        readonly rollback_timeout_ms: f64 => "rollbackTimeoutMs";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    internal named host CapabilityStartupDependencies {
        readonly registry: ModelRegistry => "registry";
        readonly logger: SdkLogger => "logger";
        readonly resources: RuntimeResources => "resources";
    }
}

record! {
    exported named host ActivatedRuntimeCapabilities {
        #[doc = "Generation AND embedding registrations, in installation order (Requirement 11.7)."]
        readonly providers: ReadonlyArray<ProviderRegistration> => "providers";
        #[doc = "Owned here so it exists even when no embedding plugin was supplied."]
        readonly embedding_registry: EmbeddingRegistry => "embeddingRegistry";
        readonly exporters: RuntimeExporters => "exporters";
    }
}

publish_schema! {
    emit {
        link(type_only [[SdkLogger]] from "../logging/types.ts");
        section();
        link(type_only [[ModelRegistry]] from "../runtime/registry.ts");
        section();
        link(type_only [[ProviderRegistration]] from "./provider/activation.ts");
        link(type_only [[RuntimeCapabilityPlan]] from "./preflight.ts");
        item(CapabilityStartupOptions);
        item(CapabilityStartupDependencies);
        item(ActivatedRuntimeCapabilities);
    }
}
