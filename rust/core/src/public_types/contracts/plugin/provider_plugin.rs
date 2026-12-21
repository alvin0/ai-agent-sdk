//! Core contract schema for `plugin/provider-plugin.ts`.

use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::stream::chunk::StreamChunk;
use crate::public_types::*;
schema_ref!(host ModelAdapter => "ModelAdapter");

alias! {
    exported StreamMiddleware = JsFn<(Arg<symbols::Options, GenerateOptions>, Arg<symbols::Next, JsFn<(),
        AsyncIterable<StreamChunk>>>, Arg<symbols::Context, ModelInvocationContext>,), AsyncIterable<StreamChunk>>;
}

record! {
    exported named host AdapterRegistrationHandle {
        call call: JsFn<(), Void> => "";
        method replace: JsFn<(Arg<symbols::Providers, ReadonlyArray<String>>,), Void> => "replace";
    }
}

record! {
    exported named host ModelProviderRegistrar {
        method register_adapter: JsFn<(Arg<symbols::Routes, ReadonlyArray<String>>, Arg<symbols::Adapter,
            ModelAdapter>,), AdapterRegistrationHandle> => "registerAdapter";
        method r#use: JsFn<(Arg<symbols::Middleware, StreamMiddleware>,), JsFn<(), Void>> => "use";
    }
}

union! {
    internal inline host ModelProviderPluginSetupResultUnion {
        Void(Void),
        Branch2(Box<Group<JsFn<(), Void>>>),
    }
}

record! {
    exported named host ModelProviderPlugin {
        readonly id: String => "id";
        readonly display_name: String => "displayName";
        #[doc = "Stable provider family; legacy plugins default to their plugin id."]
        readonly family: String => "family", "Option::is_none";
        method setup: JsFn<(Arg<symbols::Registrar, ModelProviderRegistrar>,),
            ModelProviderPluginSetupResultUnion> => "setup";
    }
}

record! {
    exported named host PluginRegistrationHandle {
        call call: JsFn<(), Void> => "";
        readonly plugin_id: String => "pluginId";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelAdapter]] from "../contract/adapter.ts");
        link(type_only [[GenerateOptions]] from "../contract/generate-options.ts");
        section();
        link(type_only [[ModelInvocationContext]] from "../observation/report.ts");
        link(type_only [[StreamChunk]] from "../stream/chunk.ts");
        item(StreamMiddleware);
        item(AdapterRegistrationHandle);
        item(ModelProviderRegistrar);
        item(ModelProviderPlugin);
        item(PluginRegistrationHandle);
    }
}
