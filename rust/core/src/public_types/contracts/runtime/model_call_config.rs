//! Core contract schema for `runtime/model-call-config.ts`.

use crate::public_types::contracts::observation::context::ObservationRunScope;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::port::DeliveryMode;
use crate::public_types::contracts::observation::port::ObservationPort;
use crate::public_types::contracts::observation::port::ObservationSpan;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::contracts::runtime::model_call_handle::CreateModelCallHandleOptions;
use crate::public_types::*;
schema_ref!(data DeliveryTracker [DeliveryTracker] => "DeliveryTracker");
projected_ref!(JsonObject => "JsonObject" = Obj);
schema_ref!(host ModelCallAttempts => "ModelCallAttempts");

literals! {
    internal inline ModelCallHostMakeEventPhaseValue {
        Start => "start",
        End => "end",
    }
}

literals! {
    internal inline ModelCallHostMakeEventResultValueValue {
        SdkModelCall => "sdk.model.call",
    }
}

record! {
    internal named host ModelCallHost {
        readonly input: CreateModelCallHandleOptions => "input";
        readonly scope: ObservationRunScope => "scope";
        readonly span: ObservationSpan => "span";
        readonly port: ObservationPort => "port";
        readonly tracker: DeliveryTracker => "tracker";
        readonly run_id: String => "runId";
        readonly model_call_id: String => "modelCallId";
        readonly started_at: String => "startedAt";
        readonly started_monotonic: f64 => "startedMonotonic";
        readonly mode: DeliveryMode => "mode";
        readonly make_event: JsFn<(Arg<symbols::Phase, ModelCallHostMakeEventPhaseValue>, Arg<symbols::Data2,
            JsonObject>,), ObservationEvent<ModelCallHostMakeEventResultValueValue, Defaulted<JsonObject>>>
            => "makeEvent";
        readonly capture: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            Void> => "capture";
        readonly accounting: ModelCallAttempts => "accounting";
        readonly effective_context: ModelInvocationContext => "effectiveContext";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelInvocationContext]] from "../observation/report.ts");
        section();
        link(type_only [[JsonObject]] from "../primitives/json.ts");
        section();
        binding([type ObservationRunScope] "");
        section();
        binding([type ObservationEvent] "");
        section();
        binding([type DeliveryMode] ",");
        binding([type ObservationPort] ",");
        binding([type ObservationSpan] "");
        section();
        binding([type DeliveryTracker] "");
        section();
        link(type_only [[CreateModelCallHandleOptions]] from "./model-call-handle.ts");
        item(ModelCallHost);
    }
}
