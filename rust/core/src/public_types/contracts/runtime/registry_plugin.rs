//! Core contract schema for `runtime/registry-plugin.ts`.

use crate::public_types::contracts::plugin::provider_plugin::StreamMiddleware;
use crate::public_types::contracts::runtime::model_stream::RuntimeAdapterRegistration;
use crate::public_types::*;
schema_ref!(host RegistryAdapterStore => "RegistryAdapterStore");
schema_ref!(host ModelAdapter => "ModelAdapter");

alias! {
    internal AdapterRegistration = RuntimeAdapterRegistration;
}

record! {
    internal named data PluginOwner {
        readonly plugin_id: String => "pluginId";
        readonly family: String => "family";
    }
}

record! {
    exported named host PluginInstallationHost {
        readonly adapters: RegistryAdapterStore => "adapters";
        readonly middleware: Vec<StreamMiddleware> => "middleware";
        readonly plugins: Map<String, InstalledPlugin> => "plugins";
        method prepare_routes: JsFn<(Arg<symbols::Routes, ReadonlyArray<String>>, Arg<symbols::Adapter,
            ModelAdapter>, Arg<symbols::Owned, ReadonlySet<String>>, Arg<symbols::Owner, PluginOwner>,),
            Vec<AdapterRegistration>> => "prepareRoutes";
        method emit_adapters_updated: JsFn<(), Void> => "emitAdaptersUpdated";
    }
}

record! {
    exported named host InstalledPlugin {
        readonly routes: ReadonlySet<String> => "routes";
        readonly registrations: ReadonlyArray<AdapterRegistration> => "registrations";
        readonly middleware: ReadonlyArray<StreamMiddleware> => "middleware";
        readonly cleanup: JsFn<(), Void> => "cleanup", "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelAdapter]] from "../contract/adapter.ts");
        section();
        binding([type ModelProviderPlugin] ",");
        binding([type PluginRegistrationHandle] ",");
        binding([type StreamMiddleware] "");
        section();
        link(type_only [[RuntimeAdapterRegistration]] from "./model-stream.ts");
        link(type_only [[RegistryAdapterStore]] from "./registry-topology.ts");
        item(AdapterRegistration);
        item(PluginOwner);
        item(PluginInstallationHost);
        item(InstalledPlugin);
    }
}
