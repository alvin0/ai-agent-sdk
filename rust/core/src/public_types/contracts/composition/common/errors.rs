//! Core contract schema for `composition/common/errors.ts`.

use crate::public_types::*;
schema_ref!(data CapabilityIdentityConflict [CapabilityIdentityConflict] => "CapabilityIdentityConflict");

literals! {
    exported named RuntimeConstructionFailureReason {
        Invalid => "invalid",
        Failed => "failed",
        TimedOut => "timed-out",
        Aborted => "aborted",
    }
}

literals! {
    exported named RuntimeConstructionFailureCode {
        CAPABILITYKINDMISMATCH => "CAPABILITY_KIND_MISMATCH",
        CAPABILITYAPIUNSUPPORTED => "CAPABILITY_API_UNSUPPORTED",
        CAPABILITYIDCONFLICT => "CAPABILITY_ID_CONFLICT",
        PROVIDERROUTECONFLICT => "PROVIDER_ROUTE_CONFLICT",
        PROVIDEROPERATIONCONFLICT => "PROVIDER_OPERATION_CONFLICT",
        PROVIDERSETUPASYNCUNSUPPORTED => "PROVIDER_SETUP_ASYNC_UNSUPPORTED",
        OBSERVATIONBOUNDARYUNSUPPORTED => "OBSERVATION_BOUNDARY_UNSUPPORTED",
        CAPABILITYSTARTUPFAILED => "CAPABILITY_STARTUP_FAILED",
        CAPABILITYSTARTUPTIMEOUT => "CAPABILITY_STARTUP_TIMEOUT",
        CAPABILITYSTARTUPABORTED => "CAPABILITY_STARTUP_ABORTED",
    }
}

literals! {
    internal inline RuntimeConstructionComponentProviderPluginKindValue {
        ProviderPlugin => "provider-plugin",
    }
}

record! {
    internal inline data RuntimeConstructionComponentProviderPluginShape {
        readonly kind: RuntimeConstructionComponentProviderPluginKindValue => "kind";
        readonly id: String => "id";
    }
}

literals! {
    internal inline RuntimeConstructionComponentObservationExporterKindValue {
        ObservationExporter => "observation-exporter",
    }
}

record! {
    internal inline data RuntimeConstructionComponentObservationExporterShape {
        readonly kind: RuntimeConstructionComponentObservationExporterKindValue => "kind";
        readonly id: String => "id";
    }
}

union! {
    exported named data RuntimeConstructionComponent {
        ProviderPlugin(Box<RuntimeConstructionComponentProviderPluginShape>),
        ObservationExporter(Box<RuntimeConstructionComponentObservationExporterShape>),
    }
}

literals! {
    internal inline RuntimeComponentCloseReportKindValue {
        ProviderRegistration => "provider-registration",
        ObservationExporter => "observation-exporter",
        AgentTeam => "agent-team",
    }
}

literals! {
    internal inline RuntimeComponentCloseReportStatusValue {
        Closed => "closed",
        Failed => "failed",
        TimedOut => "timed-out",
    }
}

record! {
    internal inline data RuntimeComponentCloseReportErrorShape {
        readonly code: String => "code";
        readonly stage: String => "stage";
        readonly message: String => "message";
    }
}

record! {
    exported named data RuntimeComponentCloseReport {
        readonly kind: RuntimeComponentCloseReportKindValue => "kind";
        readonly id: String => "id";
        readonly status: RuntimeComponentCloseReportStatusValue => "status";
        readonly error: RuntimeComponentCloseReportErrorShape => "error", "Option::is_none";
    }
}

record! {
    #[doc = "One entry of a whole-input failure sweep."]
    #[doc = ""]
    #[doc = "Declared here rather than beside the preflight that produces it so"]
    #[doc = "{@link ConstructionFailure} can carry it without importing a composition"]
    #[doc = "phase. `ProviderPreflightFailure` narrows `code` to the subset a provider"]
    #[doc = "sweep can produce."]
    exported named data RuntimeConstructionAggregateEntry {
        #[doc = "Position in the caller's input list."]
        readonly index: f64 => "index";
        readonly code: RuntimeConstructionFailureCode => "code";
        #[doc = "Present only when the id was readable as inert, bounded data."]
        readonly plugin_id: String => "pluginId", "Option::is_none";
        #[doc = "The earlier index this entry collides with, for conflict codes."]
        readonly conflicts_with_index: f64 => "conflictsWithIndex", "Option::is_none";
    }
}

literals! {
    internal inline ConstructionFailureStageValue {
        Preflight => "preflight",
        ProviderSetup => "provider-setup",
        ExporterReady => "exporter-ready",
        Activation => "activation",
    }
}

record! {
    exported named data ConstructionFailure {
        readonly failure_code: RuntimeConstructionFailureCode => "failureCode";
        readonly stage: ConstructionFailureStageValue => "stage";
        readonly reason: RuntimeConstructionFailureReason => "reason";
        readonly component: RuntimeConstructionComponent => "component", "Option::is_none";
        readonly conflict: CapabilityIdentityConflict => "conflict", "Option::is_none";
        readonly cleanup: ReadonlyArray<RuntimeComponentCloseReport> => "cleanup", "Option::is_none";
        #[doc = "Every failure the sweep found, not just the reported one."]
        #[doc = ""]
        #[doc = "`failureCode` stays the FIRST failure's code so existing assertions keep"]
        #[doc = "their meaning; this list is purely additive (DD-3)."]
        readonly aggregate: ReadonlyArray<RuntimeConstructionAggregateEntry> => "aggregate", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(RuntimeConstructionFailureReason);
        item(RuntimeConstructionFailureCode);
        link(type_only [[CapabilityIdentityConflict]] from "../../errors/capability-identity.ts");
        link(type_export [[CapabilityIdentityConflict]] from "../../errors/capability-identity.ts");
        item(RuntimeConstructionComponent);
        item(RuntimeComponentCloseReport);
        item(RuntimeConstructionAggregateEntry);
        item(ConstructionFailure);
    }
}
