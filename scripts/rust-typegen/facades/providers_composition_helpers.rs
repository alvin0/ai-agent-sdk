//! Composition helper facades: the runtime capability preflight, embedding identity plans and
//! plugin capture, and memory store and tool source definitions. Each forwards to the Rust
//! `compositionHelpers` glue with lazily read host hooks.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, surfaces};
use super::codex_surface::{hook_factory, verbatim};

/// `requireCompositionRuntime().coreJsGlue('compositionHelpers', [action, [params...], hooks()])`.
fn composed(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireCompositionRuntime", "coreJsGlue")
        .operation("compositionHelpers")
        .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None)
}

#[path = "providers_composition_helpers/embedding.rs"]
mod embedding;
pub(super) use embedding::*;
#[path = "providers_composition_helpers/models.rs"]
mod models;
pub(super) use models::*;

pub(super) fn capability_preflight(module: &mut Module) {
    capability_imports(module);
    verbatim(
        module,
        "export type { ProviderPreflightFailure, RuntimeProviderPlan } from './embedding/preflight.ts'

export interface RuntimeCapabilityPlan {
  readonly selection: ProviderSelection
  readonly providers: readonly CapturedProvider[]
  /** Embedding plugins, captured but not yet activated (Requirement 11.6). */
  readonly embeddingProviders: readonly CapturedEmbeddingProvider[]
  readonly exporters: readonly RuntimeObservationExporterRegistration[]
}",
    );
    let names = [
        "compositionPolicy",
        "checkPreflightAbort",
        "preflightRuntimeProviders",
        "preflightExporterIdentities",
        "captureProviderMethods",
        "captureEmbeddingMethods",
        "captureExporterMethods",
    ];
    hook_factory(module, &names);
    let params = &[
        ("providers", "unknown"),
        ("exporters", "unknown"),
        ("defaultProvider?", "unknown"),
        ("signal?", "AbortSignal"),
    ];
    composed(
        "preflightRuntimeCapabilities",
        params,
        "RuntimeCapabilityPlan",
        "capabilities",
    )
    .docs(&[
        "The whole runtime identity pass must finish before the first executable property is read.",
        "Providers are swept as one list across both plugin kinds, so every identity failure is reported together.",
    ])
    .emit(module);
}

pub(super) fn memory_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(module, false, &[Value("MEMORY_OPERATION_ERROR_CODES")], "./config.ts");
    link(
        module,
        false,
        &[
            Type("CapturedMemoryBinding"),
            Type("MemoryStore"),
            Type("MemoryStoreDefinition"),
        ],
        "./types.ts",
    );
    hook_factory(
        module,
        &["AgentSdkError", "compositionOptions", "MEMORY_OPERATION_ERROR_CODES"],
    );
    surfaces(
        module,
        vec![
            composed(
                "defineMemoryStore",
                &[("definition", "MemoryStoreDefinition")],
                "MemoryStore",
                "defineMemoryStore",
            )
            .docs(&["Side-effect-free author helper. It captures methods but never freezes the caller's store."]),
            composed(
                "captureMemoryBinding",
                &[("value", "unknown")],
                "CapturedMemoryBinding",
                "memoryBinding",
            ),
        ],
    );
}

pub(super) fn tool_source_definition(module: &mut Module) {
    tool_source_definition_imports(module);
    let names = [
        "AgentSdkError",
        "compositionPolicy",
        "scalar",
        "arrayData",
        "objectValue",
        "ownData",
        "capabilityIdentityError",
        "TOOL_SOURCE_API_VERSION",
        "TOOL_SOURCE_ERROR_CODES",
    ];
    hook_factory(module, &names);
    surfaces(
        module,
        vec![
            composed(
                "defineToolSource",
                &[("definition", "ToolSourceDefinition")],
                "ToolSource",
                "defineToolSource",
            ),
            composed(
                "captureToolSources",
                &[("value", "unknown")],
                "readonly CapturedToolSource[]",
                "toolSources",
            ),
        ],
    );
    verbatim(
        module,
        "interface SourceFault {
  readonly code?: string
  readonly message: string
  readonly conflict?: { namespace: 'tool-source-id' | 'tool-name'; firstIndex: number; secondIndex: number }
}",
    );
    composed(
        "toolSourceError",
        &[("fault", "SourceFault")],
        "AgentSdkError",
        "toolSourceError",
    )
    .emit(module);
}

pub(super) fn select_batch(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Type("DeliveryQueueEntry")], "./types.ts");
    verbatim(
        module,
        "interface BatchLimits {
  readonly maxBatchEvents: number
  readonly maxBatchBytes: number
}",
    );
    hook_factory(module, &["requireRustRuntime"]);
    let params = &[
        ("entries", "readonly DeliveryQueueEntry[]"),
        ("start", "number"),
        ("emptyBytes", "number"),
        ("limits", "BatchLimits"),
    ];
    composed("selectBatch", params, "DeliveryQueueEntry[]", "selectBatch")
        .docs(&["Take the longest prefix from `start` that fits one batch, summing each entry's measured size."])
        .emit(module);
}

pub(super) fn team_options(module: &mut Module) {
    link(module, false, &[Value("memberName")], "../../agent/team/common.ts");
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(
        module,
        false,
        &[Value("captureRuntimeSessionOptions")],
        "../agent/options.ts",
    );
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../identity/error.ts",
    );
    let types = [
        Type("AgentTeamMemberInput"),
        Type("RuntimeAgentTeamEvent"),
        Type("RuntimeAgentTeamOptions"),
    ];
    link(module, false, &types, "./types.ts");
    verbatim(
        module,
        "export interface CapturedTeamMember extends AgentTeamMemberInput {
  readonly role: 'lead' | 'peer'
  readonly session: NonNullable<AgentTeamMemberInput['session']>
}

export interface CapturedRuntimeTeamOptions extends RuntimeAgentTeamOptions {
  readonly members: readonly CapturedTeamMember[]
  readonly onEvent?: (event: RuntimeAgentTeamEvent) => void
  readonly onAgentEvent?: Exclude<RuntimeAgentTeamOptions['onAgentEvent'], undefined>
}",
    );
    hook_factory(
        module,
        &[
            "memberName",
            "captureRuntimeSessionOptions",
            "compositionOptions",
            "capabilityIdentityError",
        ],
    );
    composed(
        "captureRuntimeTeamOptions",
        &[("value", "unknown")],
        "CapturedRuntimeTeamOptions",
        "teamOptions",
    )
    .emit(module);
}

fn tool_source_definition_imports(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    let composition = [
        Value("compositionPolicy"),
        Value("requireCompositionRuntime"),
        Value("scalar"),
    ];
    link(module, false, &composition, "../../internal/rust-host/composition.ts");
    link(
        module,
        false,
        &[Value("arrayData"), Value("objectValue"), Value("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../identity/error.ts",
    );
    link(
        module,
        false,
        &[Value("TOOL_SOURCE_API_VERSION"), Value("TOOL_SOURCE_ERROR_CODES")],
        "./config.ts",
    );
    link(
        module,
        false,
        &[
            Type("CapturedToolSource"),
            Type("ToolSource"),
            Type("ToolSourceDefinition"),
        ],
        "./types.ts",
    );
}

fn capability_imports(module: &mut Module) {
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../internal/rust-host/composition.ts",
    );
    link(module, false, &[Value("checkPreflightAbort")], "./common/errors.ts");
    let embedding = [
        Value("captureEmbeddingMethods"),
        Value("preflightRuntimeProviders"),
        Type("CapturedEmbeddingProvider"),
    ];
    link(module, false, &embedding, "./embedding/preflight.ts");
    link(
        module,
        false,
        &[Value("captureExporterMethods"), Value("preflightExporterIdentities")],
        "./exporter/preflight.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeObservationExporterRegistration")],
        "./exporter/types.ts",
    );
    link(
        module,
        false,
        &[Value("captureProviderMethods")],
        "./provider/preflight.ts",
    );
    link(
        module,
        false,
        &[Type("CapturedProvider"), Type("ProviderSelection")],
        "./provider/types.ts",
    );
}
