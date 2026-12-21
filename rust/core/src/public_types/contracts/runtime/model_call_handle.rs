//! Core contract schema for `runtime/model-call-handle.ts`.

use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::stream::chunk::StreamChunk;
use crate::public_types::*;

literals! {
    internal inline CreateModelCallHandleOptionsDispatchStateResultValue {
        NotSent => "not-sent",
        Unknown => "unknown",
    }
}

record! {
    exported named host CreateModelCallHandleOptions {
        readonly options: GenerateOptions => "options";
        readonly provider_family: String => "providerFamily", "Option::is_none";
        readonly provider_plugin_id: String => "providerPluginId", "Option::is_none";
        readonly is_retryable: JsFn<(Arg<symbols::Code, String>,), bool> => "isRetryable", "Option::is_none";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
        readonly default_observation: ObservationPort => "defaultObservation", "Option::is_none";
        readonly resource: ObservationResource => "resource";
        readonly route_present: bool => "routePresent";
        readonly dispatch_state: JsFn<(), CreateModelCallHandleOptionsDispatchStateResultValue> => "dispatchState";
        readonly stream: JsFn<(Arg<symbols::Context, ModelInvocationContext>,), AsyncIterable<StreamChunk>> => "stream";
    }
}

publish_schema! {
    emit {
        link(type_only [[GenerateOptions]] from "../contract/generate-options.ts");
        link(type_only [[StreamChunk]] from "../stream/chunk.ts");
        link(type_only [[ObservationResource]] from "../observation/event.ts");
        link(type_only [[ObservationPort]] from "../observation/port.ts");
        link(type_only [[ModelCallHandle], [ModelInvocationContext]] from "../observation/report.ts");
        section();
        item(CreateModelCallHandleOptions);
    }
}
