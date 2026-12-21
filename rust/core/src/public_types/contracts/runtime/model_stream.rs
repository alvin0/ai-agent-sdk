//! Core contract schema for `runtime/model-stream.ts`.

use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::contract::model_info::ProviderInfo;
use crate::public_types::contracts::contract::model_info::ResolvedModelInfo;
use crate::public_types::contracts::contract::model_info::RuntimeDefaults;
use crate::public_types::contracts::contract::retry_policy::ResolvedRetryPolicy;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::stream::chunk::StreamChunk;
use crate::public_types::*;
schema_ref!(host ModelAdapter => "ModelAdapter");
schema_ref!(data CallConfig [CallConfig] => "CallConfig");

record! {
    exported named host RuntimeAdapterRegistration {
        readonly adapter: ModelAdapter => "adapter";
        readonly provider: ProviderInfo => "provider";
        readonly retry_policy: ResolvedRetryPolicy => "retryPolicy";
        readonly plugin_id: String => "pluginId", "Option::is_none";
        readonly family: String => "family", "Option::is_none";
    }
}

record! {
    exported named host PreparedDispatch {
        readonly registration: RuntimeAdapterRegistration => "registration";
        readonly config: CallConfig => "config";
        readonly model_info: ResolvedModelInfo => "modelInfo";
        readonly dispatch: JsFn<(Arg<symbols::Options, GenerateOptions>, Arg<symbols::Context,
            ModelInvocationContext>,), AsyncIterable<StreamChunk>> => "dispatch";
    }
}

union! {
    internal inline host AdapterStreamInputRegisteredAdapterResultUnion {
        ModelAdapter(Box<ModelAdapter>),
        Undefined(Undefined),
    }
}

record! {
    exported named host AdapterStreamInput {
        readonly options: GenerateOptions => "options";
        readonly context: ModelInvocationContext => "context";
        readonly on_dispatch: JsFn<(), Void> => "onDispatch";
        readonly prepared: PreparedDispatch => "prepared", "Option::is_none";
        readonly max_catalog_bytes: f64 => "maxCatalogBytes";
        readonly defaults: RuntimeDefaults => "defaults";
        readonly registration: JsFn<(Arg<symbols::Provider, String>,), RuntimeAdapterRegistration> => "registration";
        readonly registered_adapter: JsFn<(Arg<symbols::Provider, String>,),
            AdapterStreamInputRegisteredAdapterResultUnion> => "registeredAdapter";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelAdapter]] from "../contract/adapter.ts");
        section();
        binding([type CallConfig] "");
        section();
        link(type_only [[GenerateOptions]] from "../contract/generate-options.ts");
        section();
        link(type_only [[ProviderInfo], [ResolvedModelInfo], [RuntimeDefaults]] from "../contract/model-info.ts");
        link(type_only [[ResolvedRetryPolicy]] from "../contract/retry-policy.ts");
        section();
        link(type_only [[ModelInvocationContext]] from "../observation/report.ts");
        link(type_only [[StreamChunk]] from "../stream/chunk.ts");
        section();
        item(RuntimeAdapterRegistration);
        item(PreparedDispatch);
        item(AdapterStreamInput);
    }
}
