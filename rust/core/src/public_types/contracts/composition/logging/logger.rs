//! Core contract schema for `composition/logging/logger.ts`.

use crate::public_types::contracts::logging::types::LogLevel;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::ObservationResource;
use crate::public_types::contracts::observation::telemetry_types::ContentRedactor;
use crate::public_types::*;
projected_ref!(JsonObject => "JsonObject" = Obj);
schema_ref!(host RuntimePlatform => "RuntimePlatform");

record! {
    exported named data RuntimeLoggerContext {
        readonly scope: String => "scope", "Option::is_none";
        readonly fields: Readonly<JsonObject> => "fields", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeLoggerTargetContentValue {
        None => "none",
        Metadata => "metadata",
    }
}

literals! {
    internal inline RuntimeLoggerTargetCaptureResultStatusValue {
        Accepted => "accepted",
        Rejected => "rejected",
        Disabled => "disabled",
    }
}

record! {
    internal inline data RuntimeLoggerTargetCaptureResultShape {
        readonly status: RuntimeLoggerTargetCaptureResultStatusValue => "status";
    }
}

literals! {
    internal inline RuntimeLoggerTargetIntegrationOutcomeValue {
        Accepted => "accepted",
        Filtered => "filtered",
        Rejected => "rejected",
    }
}

record! {
    exported named host RuntimeLoggerTarget {
        readonly resource: ObservationResource => "resource";
        readonly platform: RuntimePlatform => "platform";
        readonly content: RuntimeLoggerTargetContentValue => "content";
        readonly minimum_level: LogLevel => "minimumLevel";
        readonly redactors: ReadonlyArray<ContentRedactor> => "redactors";
        readonly include_error_stacks: bool => "includeErrorStacks";
        method is_closed: JsFn<(), bool> => "isClosed";
        method capture: JsFn<(Arg<symbols::Event, Bare<ObservationEvent, symbols::ObservationEvent>>,),
            RuntimeLoggerTargetCaptureResultShape> => "capture";
        method integration: JsFn<(Arg<symbols::Outcome, RuntimeLoggerTargetIntegrationOutcomeValue>,), Void>
            => "integration";
    }
}

publish_schema! {
    emit {
        binding([type JsonObject] "");
        section();
        link(type_only [[CorrelationContext], [ObservationEvent], [ObservationResource]] from
            "../../observation/index.ts");
        link(type_only [[LogLevel], [SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ContentRedactor]] from "../../observation/telemetry-types.ts");
        section();
        link(type_only [[RuntimePlatform]] from "../../platform/adapter.ts");
        section();
        item(RuntimeLoggerContext);
        item(RuntimeLoggerTarget);
    }
}
