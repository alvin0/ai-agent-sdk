//! Core contract schema for `composition/runtime/types.ts`.

use crate::public_types::RuntimeAgent;
use crate::public_types::RuntimeAgentBindingInput;
use crate::public_types::contracts::composition::common::errors::RuntimeComponentCloseReport;
use crate::public_types::contracts::composition::embedding::plugin_types::ComposableRuntimeProviderPlugin;
use crate::public_types::contracts::composition::exporter::types::RuntimeObservationExporterRegistration;
use crate::public_types::contracts::composition::lifecycle::types::RuntimeOperationCloseSummary;
use crate::public_types::contracts::composition::model_catalog::types::RuntimeModelCatalogSnapshot;
use crate::public_types::contracts::composition::observation::port::RuntimeDiagnosticSnapshot;
use crate::public_types::contracts::composition::provider::types::RuntimeProviderInfo;
use crate::public_types::contracts::composition::team::types::RuntimeAgentTeam;
use crate::public_types::contracts::composition::team::types::RuntimeAgentTeamOptions;
use crate::public_types::contracts::contract::model_info::ModelCatalogOptions;
use crate::public_types::contracts::contract::model_info::RuntimeDefaults;
use crate::public_types::contracts::embedding::handle::EmbeddingModelHandle;
use crate::public_types::contracts::embedding::handle::EmbeddingModelOptions;
use crate::public_types::contracts::logging::types::LogLevel;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::observation::event::ObservationResourceInput;
use crate::public_types::contracts::observation::port::DeliveryMode;
use crate::public_types::contracts::observation::port::ObservationSpan;
use crate::public_types::contracts::observation::port::OpenObservationSpanInput;
use crate::public_types::contracts::observation::telemetry_types::ContentRedactor;
use crate::public_types::contracts::observation::telemetry_types::ObservationProcessor;
use crate::public_types::*;
schema_ref!(host ImportedExperimentalCodeModeProvider => "ExperimentalCodeModeProvider" from
    "../../agent/tool/code-mode.ts");
schema_ref!(data RuntimeObservationHealthSnapshot [RuntimeObservationHealthSnapshot] =>
    "RuntimeObservationHealthSnapshot"
);
projected_ref!(JsonObject => "JsonObject" = Obj);

literals! {
    internal inline RuntimeOwnerObservabilityOptionsContentValue {
        None => "none",
        Metadata => "metadata",
    }
}

record! {
    exported named host RuntimeOwnerObservabilityOptions {
        readonly mode: DeliveryMode => "mode", "Option::is_none";
        readonly content: RuntimeOwnerObservabilityOptionsContentValue => "content", "Option::is_none";
        readonly minimum_log_level: LogLevel => "minimumLogLevel", "Option::is_none";
        readonly exporters: ReadonlyArray<RuntimeObservationExporterRegistration> => "exporters", "Option::is_none";
        readonly processors: ReadonlyArray<ObservationProcessor> => "processors", "Option::is_none";
        readonly redactors: ReadonlyArray<ContentRedactor> => "redactors", "Option::is_none";
        readonly include_error_stacks: bool => "includeErrorStacks", "Option::is_none";
        readonly open_span: JsFn<(Arg<symbols::Input, OpenObservationSpanInput>,), ObservationSpan> =>
            "openSpan", "Option::is_none";
        readonly max_queue_events: f64 => "maxQueueEvents", "Option::is_none";
        readonly max_queue_bytes: f64 => "maxQueueBytes", "Option::is_none";
        readonly max_batch_events: f64 => "maxBatchEvents", "Option::is_none";
        readonly max_batch_bytes: f64 => "maxBatchBytes", "Option::is_none";
        readonly flush_timeout_ms: f64 => "flushTimeoutMs", "Option::is_none";
        readonly shutdown_timeout_ms: f64 => "shutdownTimeoutMs", "Option::is_none";
    }
}

record! {
    exported named data RuntimeObservationResourceInput extends [ObservationResourceInput] flatten [base:
        ObservationResourceInput] {
    }
}

record! {
    #[doc = "Internal I3 owner input. Remaining public agent/processor fields join at their composition layer."]
    exported named host RuntimeOwnerOptions {
        readonly experimental_code_mode: ImportedExperimentalCodeModeProvider => "experimentalCodeMode",
            "Option::is_none";
        #[doc = "Both provider plugin kinds in ONE list, discriminated by `kind` at preflight."]
        #[doc = ""]
        #[doc = "A single list rather than a second `embeddingProviders` field is what keeps"]
        #[doc = "ordering, preflight failure indexes and the shared rollback list meaningful"]
        #[doc = "across kinds: `provider-2` names the third entry the caller wrote, whichever"]
        #[doc = "kind it is (Requirement 11.4)."]
        readonly providers: ReadonlyArray<ComposableRuntimeProviderPlugin> => "providers";
        readonly default_provider: String => "defaultProvider", "Option::is_none";
        #[doc = "SDK-wide fallbacks (context window, output cap, accepted modalities) for"]
        #[doc = "every route this runtime owns, used only when neither a model nor its"]
        #[doc = "route names a value. See {@link RuntimeDefaults}."]
        readonly defaults: RuntimeDefaults => "defaults", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly resource: RuntimeObservationResourceInput => "resource", "Option::is_none";
        readonly observability: RuntimeOwnerObservabilityOptions => "observability", "Option::is_none";
        readonly close_timeout_ms: f64 => "closeTimeoutMs", "Option::is_none";
        readonly startup_timeout_ms: f64 => "startupTimeoutMs", "Option::is_none";
        readonly diagnostic_max_events: f64 => "diagnosticMaxEvents", "Option::is_none";
        readonly diagnostic_max_bytes: f64 => "diagnosticMaxBytes", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeCloseReportStateValue {
        Closed => "closed",
    }
}

literals! {
    internal inline RuntimeCloseReportQuiescenceEndValue {
        Settled => "settled",
        Timeout => "timeout",
        CallerAbort => "caller-abort",
    }
}

record! {
    exported named data RuntimeCloseReport {
        readonly state: RuntimeCloseReportStateValue => "state";
        readonly quiescence_end: RuntimeCloseReportQuiescenceEndValue => "quiescenceEnd";
        readonly deadline_reached: bool => "deadlineReached";
        readonly active_runs_at_close: f64 => "activeRunsAtClose";
        readonly aborted_runs: f64 => "abortedRuns";
        readonly unsettled_runs: f64 => "unsettledRuns";
        readonly operations: ReadonlyArray<RuntimeOperationCloseSummary> => "operations";
        readonly components: ReadonlyArray<RuntimeComponentCloseReport> => "components";
        readonly observation_health: RuntimeObservationHealthSnapshot => "observationHealth";
    }
}

record! {
    internal inline data RuntimeCompositionViewLoggerContextShape {
        readonly scope: String => "scope", "Option::is_none";
        readonly fields: Readonly<JsonObject> => "fields", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeCompositionViewCloseOptionsShape {
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    exported named host RuntimeCompositionView {
        method providers: JsFn<(), ReadonlyArray<RuntimeProviderInfo>> => "providers";
        method model_catalog: JsFn<(Arg<symbols::Route, String>, OptArg<symbols::Options,
            ModelCatalogOptions>,), Promise<RuntimeModelCatalogSnapshot>> => "modelCatalog";
        #[doc = "Resolve one route + model into an {@link EmbeddingModelHandle}, synchronously."]
        #[doc = ""]
        #[doc = "Deliberately NOT a promise and deliberately not routed through an agent: it"]
        #[doc = "admits, captures the options and resolves an adapter, so a document indexing"]
        #[doc = "service pays for none of the agent, team or session machinery"]
        #[doc = "(Requirements 3.1, 3.4, 19.4). A route with no embedding adapter — including"]
        #[doc = "one that carries only a generation adapter — fails here with"]
        #[doc = "`EMBEDDING_ADAPTER_MISSING` rather than at the first `embed()`"]
        #[doc = "(Requirement 3.5), and a runtime that has begun closing refuses to hand out"]
        #[doc = "a handle at all (Requirement 12.6)."]
        method embedding_model: JsFn<(Arg<symbols::Options, EmbeddingModelOptions>,), EmbeddingModelHandle>
            => "embeddingModel";
        method agent: JsFn<(Arg<symbols::Definition, RuntimeAgentBindingInput>,), RuntimeAgent> => "agent";
        method team: JsFn<(Arg<symbols::Options, RuntimeAgentTeamOptions>,), RuntimeAgentTeam> => "team";
        method logger: JsFn<(OptArg<symbols::Context, RuntimeCompositionViewLoggerContextShape>,), SdkLogger>
            => "logger";
        method diagnostics: JsFn<(), RuntimeDiagnosticSnapshot> => "diagnostics";
        method close: JsFn<(OptArg<symbols::Options, RuntimeCompositionViewCloseOptionsShape>,),
            Promise<RuntimeCloseReport>> => "close";
    }
}

record! {
    exported named host AgentRuntime extends [RuntimeCompositionView] flatten [base: RuntimeCompositionView] {
    }
}

record! {
    exported named host AgentRuntimeOptions extends [RuntimeOwnerOptions] flatten [base: RuntimeOwnerOptions] {
    }
}

alias! {
    exported DiagnosticSnapshot = RuntimeDiagnosticSnapshot;
}

publish_schema! {
    emit {
        link(type_only [[JsonObject]] from "../../primitives/index.ts");
        link(type_only [[RuntimeDefaults]] from "../../contract/model-info.ts");
        link(type_only [[DeliveryMode], [ObservationResourceInput]] from "../../observation/index.ts");
        link(type_only [[LogLevel], [SdkLogger]] from "../../logging/types.ts");
        link(type_only [[ContentRedactor], [ObservationProcessor]] from "../../observation/telemetry-types.ts");
        link(type_only [[ObservationSpan], [OpenObservationSpanInput]] from "../../observation/index.ts");
        link(type_only [[RuntimeDiagnosticSnapshot]] from "../observation/port.ts");
        link(type_only [[RuntimeObservationHealthSnapshot]] from "../observation/health.ts");
        link(type_only [[RuntimeObservationExporterRegistration]] from "../exporter/types.ts");
        link(type_only [[RuntimeComponentCloseReport]] from "../common/errors.ts");
        link(type_only [[RuntimeOperationCloseSummary]] from "../lifecycle/types.ts");
        link(type_only [[RuntimeProviderInfo]] from "../provider/types.ts");
        link(type_only [[ComposableRuntimeProviderPlugin]] from "../embedding/plugin-types.ts");
        link(type_only [[EmbeddingModelHandle], [EmbeddingModelOptions]] from "../../embedding/handle.ts");
        link(type_only [[RuntimeAgent], [RuntimeAgentBindingInput]] from "../agent/types.ts");
        link(type_only [[ModelCatalogOptions]] from "../../contract/model-info.ts");
        link(type_only [[RuntimeModelCatalogSnapshot]] from "../model-catalog/types.ts");
        link(type_only [[RuntimeAgentTeam], [RuntimeAgentTeamOptions]] from "../team/types.ts");
        item(RuntimeOwnerObservabilityOptions);
        item(RuntimeObservationResourceInput);
        item(RuntimeOwnerOptions);
        item(RuntimeCloseReport);
        item(RuntimeCompositionView);
        item(AgentRuntime);
        item(AgentRuntimeOptions);
        item(DiagnosticSnapshot);
    }
}
