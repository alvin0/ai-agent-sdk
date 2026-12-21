//! Core contract schema for `composition/embedding/plugin-types.ts`.

use crate::public_types::contracts::composition::provider::types::ComposableModelProviderPlugin;
use crate::public_types::contracts::composition::provider::types::ModelTarget;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::plugin::provider_plugin::AdapterRegistrationHandle;
use crate::public_types::*;
schema_ref!(host EmbeddingAdapter => "EmbeddingAdapter");

record! {
    #[doc = "Host-side registrar handed to an embedding plugin's `setup()`."]
    exported named host EmbeddingProviderRegistrar {
        method register_embedding_adapter: JsFn<(Arg<symbols::Routes, ReadonlyArray<String>>,
            Arg<symbols::Adapter, EmbeddingAdapter>, OptArg<symbols::Models, ReadonlyArray<String>>,),
            AdapterRegistrationHandle> => "registerEmbeddingAdapter";
    }
}

literals! {
    internal inline ComposableEmbeddingProviderPluginKindValue {
        EmbeddingProviderPlugin => "embedding-provider-plugin",
    }
}

query!(TypeOfEMBEDDINGPROVIDERPLUGINAPIVERSION = Int<1> => "EMBEDDING_PROVIDER_PLUGIN_API_VERSION");

union! {
    internal inline host ComposableEmbeddingProviderPluginSetupResultUnion {
        Void(Void),
        Branch2(Box<Group<JsFn<(), Void>>>),
    }
}

record! {
    #[doc = "An embedding provider plugin. Its `kind` is deliberately NOT"]
    #[doc = "`'model-provider-plugin'`, so a generation host never mistakes one for the"]
    #[doc = "other and existing generation plugins need no version bump"]
    #[doc = "(Requirements 11.1, 11.2)."]
    exported named host ComposableEmbeddingProviderPlugin {
        readonly kind: ComposableEmbeddingProviderPluginKindValue => "kind";
        readonly api_version: TypeOfEMBEDDINGPROVIDERPLUGINAPIVERSION => "apiVersion";
        readonly id: String => "id";
        readonly display_name: String => "displayName";
        readonly family: String => "family", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes";
        readonly default_model: ModelTarget => "defaultModel", "Option::is_none";
        readonly setup: JsFn<(Arg<symbols::Registrar, EmbeddingProviderRegistrar>,),
            ComposableEmbeddingProviderPluginSetupResultUnion> => "setup";
    }
}

record! {
    internal inline data ComposableEmbeddingProviderRegistrarRegisterEmbeddingAdapterOptionsShape {
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
        readonly models: ReadonlyArray<String> => "models", "Option::is_none";
    }
}

record! {
    #[doc = "Helper-only view whose registrations cannot escape predeclared route claims."]
    exported named host ComposableEmbeddingProviderRegistrar {
        readonly logger: SdkLogger => "logger";
        method register_embedding_adapter: JsFn<(Arg<symbols::Adapter, EmbeddingAdapter>,
            OptArg<symbols::Options,
            ComposableEmbeddingProviderRegistrarRegisterEmbeddingAdapterOptionsShape>,),
            AdapterRegistrationHandle> => "registerEmbeddingAdapter";
    }
}

alias! {
    exported EmbeddingProviderPluginCleanupDefinition = JsFn<(), Undefined>;
}

literals! {
    internal inline EmbeddingProviderPluginDefinitionPart1Argument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
        Setup => "setup",
    }
}

union! {
    internal inline host EmbeddingProviderPluginDefinitionPart2SetupResultUnion {
        Undefined(Undefined),
        EmbeddingProviderPluginCleanupDefinition(Box<EmbeddingProviderPluginCleanupDefinition>),
    }
}

record! {
    internal inline host EmbeddingProviderPluginDefinitionPart2Shape {
        readonly setup: JsFn<(Arg<symbols::Registrar, ComposableEmbeddingProviderRegistrar>,),
            EmbeddingProviderPluginDefinitionPart2SetupResultUnion> => "setup";
    }
}

alias! {
    exported EmbeddingProviderPluginDefinition = And<Omit<ComposableEmbeddingProviderPlugin,
        EmbeddingProviderPluginDefinitionPart1Argument2Value>, EmbeddingProviderPluginDefinitionPart2Shape>;
}

union! {
    #[doc = "`RuntimeOwnerOptions.providers` accepts either kind (Requirement 11.4)."]
    exported named host ComposableRuntimeProviderPlugin {
        ComposableModelProviderPlugin(Box<ComposableModelProviderPlugin>),
        ComposableEmbeddingProviderPlugin(Box<ComposableEmbeddingProviderPlugin>),
    }
}

publish_schema! {
    emit {
        link(type_only [[EmbeddingAdapter]] from "../../embedding/adapter.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[AdapterRegistrationHandle]] from "../../plugin/provider-plugin.ts");
        link(type_only [[ComposableModelProviderPlugin], [ModelTarget]] from "../provider/types.ts");
        section();
        item(EmbeddingProviderRegistrar);
        item(ComposableEmbeddingProviderPlugin);
        item(ComposableEmbeddingProviderRegistrar);
        item(EmbeddingProviderPluginCleanupDefinition);
        item(EmbeddingProviderPluginDefinition);
        item(ComposableRuntimeProviderPlugin);
    }
}
