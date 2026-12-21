//! Core contract schema for `composition/provider/types.ts`.

use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::plugin::provider_plugin::AdapterRegistrationHandle;
use crate::public_types::contracts::plugin::provider_plugin::ModelProviderPlugin;
use crate::public_types::contracts::plugin::provider_plugin::ModelProviderRegistrar;
use crate::public_types::contracts::plugin::provider_plugin::StreamMiddleware;
use crate::public_types::*;
schema_ref!(host ModelAdapter => "ModelAdapter");

record! {
    exported named data ModelTarget {
        readonly provider: String => "provider";
        readonly id: String => "id";
    }
}

record! {
    exported named data RuntimeProviderInfo {
        readonly id: String => "id";
        readonly name: String => "name";
        readonly route: String => "route";
        readonly plugin_id: String => "pluginId";
        readonly family: String => "family";
        readonly default_model: ModelTarget => "defaultModel", "Option::is_none";
    }
}

literals! {
    internal inline ComposableModelProviderPluginKindValue {
        ModelProviderPlugin => "model-provider-plugin",
    }
}

query!(TypeOfPROVIDERPLUGINAPIVERSION = Int<1> => "PROVIDER_PLUGIN_API_VERSION");

union! {
    internal inline host ComposableModelProviderPluginSetupResultUnion {
        Void(Void),
        Branch2(Box<Group<JsFn<(), Void>>>),
    }
}

record! {
    exported named host ComposableModelProviderPlugin extends [ModelProviderPlugin] flatten [base:
        ModelProviderPlugin] {
        readonly kind: ComposableModelProviderPluginKindValue => "kind";
        readonly api_version: TypeOfPROVIDERPLUGINAPIVERSION => "apiVersion";
        readonly family: String => "family", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes";
        readonly default_model: ModelTarget => "defaultModel", "Option::is_none";
        readonly setup: JsFn<(Arg<symbols::Registrar, ModelProviderRegistrar>,),
            ComposableModelProviderPluginSetupResultUnion> => "setup";
    }
}

record! {
    #[doc = "Helper-only view whose adapter registrations cannot escape predeclared route claims."]
    exported named host ComposableModelProviderRegistrar {
        readonly logger: SdkLogger => "logger";
        method register_adapter: JsFn<(Arg<symbols::Adapter, ModelAdapter>, OptArg<symbols::Routes,
            ReadonlyArray<String>>,), AdapterRegistrationHandle> => "registerAdapter";
        method r#use: JsFn<(Arg<symbols::Middleware, StreamMiddleware>,), JsFn<(), Void>> => "use";
    }
}

alias! {
    exported ProviderPluginCleanupDefinition = JsFn<(), Undefined>;
}

literals! {
    internal inline ModelProviderPluginDefinitionPart1Argument2Value {
        Kind => "kind",
        ApiVersion => "apiVersion",
        Setup => "setup",
    }
}

union! {
    internal inline host ModelProviderPluginDefinitionPart2SetupResultUnion {
        Undefined(Undefined),
        ProviderPluginCleanupDefinition(Box<ProviderPluginCleanupDefinition>),
    }
}

record! {
    internal inline host ModelProviderPluginDefinitionPart2Shape {
        readonly setup: JsFn<(Arg<symbols::Registrar, ComposableModelProviderRegistrar>,),
            ModelProviderPluginDefinitionPart2SetupResultUnion> => "setup";
    }
}

alias! {
    exported ModelProviderPluginDefinition = And<Omit<ComposableModelProviderPlugin,
        ModelProviderPluginDefinitionPart1Argument2Value>, ModelProviderPluginDefinitionPart2Shape>;
}

record! {
    exported named data ProviderMetadata {
        readonly id: String => "id";
        readonly display_name: String => "displayName";
        readonly family: String => "family";
        readonly routes: ReadonlyArray<String> => "routes";
        readonly default_model: ModelTarget => "defaultModel", "Option::is_none";
    }
}

literals! {
    internal inline CapturedProviderSetupKeyValue {
        Setup => "setup",
    }
}

record! {
    exported named host CapturedProvider extends [ProviderMetadata] flatten [base: ProviderMetadata] {
        readonly setup: Index<ComposableModelProviderPlugin, CapturedProviderSetupKeyValue> => "setup";
    }
}

record! {
    exported named data ProviderSelection {
        readonly providers: ReadonlyArray<ProviderMetadata> => "providers";
        readonly default_provider: String => "defaultProvider", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelAdapter]] from "../../contract/adapter.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[AdapterRegistrationHandle], [ModelProviderPlugin], [ModelProviderRegistrar],
            [StreamMiddleware]] from "../../plugin/provider-plugin.ts");
        section();
        item(ModelTarget);
        item(RuntimeProviderInfo);
        item(ComposableModelProviderPlugin);
        item(ComposableModelProviderRegistrar);
        item(ProviderPluginCleanupDefinition);
        item(ModelProviderPluginDefinition);
        item(ProviderMetadata);
        item(CapturedProvider);
        item(ProviderSelection);
    }
}
