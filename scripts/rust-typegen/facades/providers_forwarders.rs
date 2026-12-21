//! Whole-file forwarders: the imports a Rust glue entry needs as hooks, the file's public types
//! projected from their Rust contract, and exported functions that each forward one glue call.

use super::super::{
    Binding::{Type, Value},
    Docs, Module, link, quote,
};

#[path = "../../../rust/core/src/team/features.rs"]
mod team_features;

#[path = "../../../rust/core/src/node/antigravity_paths.rs"]
mod auth_paths;

#[path = "../../../rust/core/src/skill/tool_names.rs"]
mod skill_tool_names;

#[path = "../../../rust/core/src/observation/companion_key.rs"]
mod companion_key;

#[path = "../../../rust/core/src/agent_loop/request_limits.rs"]
mod request_limits;

#[path = "../../../rust/core/src/agent_mode/answer_limit.rs"]
mod answer_limit;

#[path = "../../../rust/core/src/agent_definition/instruction_constants.rs"]
mod instruction_constants;

#[path = "../../../rust/core/src/agent_loop/program_constants.rs"]
#[allow(dead_code)]
mod program_constants;
use super::a2a::hooks;
use super::a2a::{Params, Slot, Surface, glue_class, surfaces};
use super::codex_surface::{comment, hook_factory};

type Imports = &'static [(&'static [&'static str], &'static str)];

/// The module comment, then value imports (types from the same path joined in) and type-only imports.
fn header(module: &mut Module, docs: Docs, values: Imports, types: Imports) {
    comment(module, docs, 0);
    for (names, path) in values {
        let mut bindings: Vec<_> = names.iter().map(|name| Value(name)).collect();
        for (types, _) in types.iter().filter(|(_, from)| from == path) {
            bindings.extend(types.iter().map(|name| Type(name)));
        }
        link(module, false, &bindings, path);
    }
    for (names, path) in types
        .iter()
        .filter(|(_, path)| !values.iter().any(|(_, from)| from == path))
    {
        let bindings: Vec<_> = names.iter().map(|name| Type(name)).collect();
        link(module, false, &bindings, path);
    }
}

/// A Rust contract's output split at its section boundaries; the counts join this module's.
fn parts(module: &mut Module, emit: fn(&mut Module)) -> Vec<String> {
    let mut schema = Module::default();
    emit(&mut schema);
    module.counts.escapes += schema.counts.escapes;
    module.counts.members += schema.counts.members;
    schema
        .finish()
        .split("// @generated section boundary\n")
        .map(str::to_owned)
        .collect()
}

/// Emits the listed sections; the others are type imports the header states.
fn place(module: &mut Module, parts: &[String], keep: &[usize]) {
    for index in keep {
        for line in parts[*index].lines() {
            module.line(line);
        }
    }
}

/// The kept sections of a Rust contract's output, in order.
fn schema(module: &mut Module, emit: fn(&mut Module), keep: &[usize]) {
    let parts = parts(module, emit);
    place(module, &parts, keep);
}

/// A named hook object such as `const host = { ... }`.
fn object(module: &mut Module, name: &str, keys: &[&str]) {
    module.line(&format!("const {name} = {{ {} }}", keys.join(", ")));
}

pub(super) fn managed_batch_host(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentPolicy"], "../../internal/rust-host/agent-policy.ts"),
            (&["agentGlue"], "../mode/glue.ts"),
            (&["errorMessage"], "./managed-outcomes.ts"),
        ],
        &[],
    );
    schema(module, crate::contracts::agent::team::managed_batch_host::emit, &[0, 1]);
    hooks(module, &["agentPolicy", "errorMessage"]);
    surfaces(module, vec![
        Surface::new("driveBatchSpawn", &[("requests", "readonly ManagedAgentSpawnRequest[]"), ("callbacks", "BatchSpawnCallbacks"), ("host", "BatchSpawnHost<T>")], "Promise<readonly BatchWorkerView[]>", "spawn")
            .bridge("", "agentGlue")
            .operation("managedBatchHost")
            .layout(&[Slot::Action, Slot::Params], Some("hooks"))
            .type_param("T"),
        Surface::new("driveBatchWorker", &[("name", "string"), ("callbacks", "BatchSpawnCallbacks"), ("host", "{ start(): Promise<ManagedAgentWorker>; worker(name: string): WorkerRuntime | undefined; cancelled(): boolean; drain(): void }")], "Promise<BatchWorkerView>", "worker")
            .bridge("", "agentGlue")
            .operation("managedBatchHost")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
    ]);
}

pub(super) fn team_internal(module: &mut Module) {
    header(module, &[], &[(&["agentGlue"], "../mode/glue.ts")], &[]);
    schema(module, crate::contracts::agent::team::team_internal::emit, &[0]);
    hooks(module, &[]);
    surfaces(
        module,
        vec![
            Surface::new(
                "registerTeamInternals",
                &[("team", "object"), ("value", "TeamInternals | TeamInternalsFactory")],
                "void",
                "register",
            )
            .bridge("", "agentGlue")
            .operation("teamInternals")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new("teamInternals", &[("team", "object")], "TeamInternals", "get")
                .bridge("", "agentGlue")
                .operation("teamInternals")
                .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "applyManagedState",
                &[("owner", "object"), ("command", "object")],
                "T",
                "apply",
            )
            .bridge("", "agentGlue")
            .operation("teamInternals")
            .layout(&[Slot::Action, Slot::Params], Some("hooks"))
            .type_param("T"),
        ],
    );
}

pub(super) fn managed_join_host(module: &mut Module) {
    header(
        module,
        &["Host effects for joining workers and delivering lead synthesis."],
        &[
            (&["createRustHost", "runRustTask"], "../../internal/rust-host/index.ts"),
            (&["requireTeamRuntime"], "./team-runtime.ts"),
            (&["recordTeamTimeline"], "./team-observation-internal.ts"),
            (&["createUserMessage"], "../../message/index.ts"),
            (&["ManagedSynthesisGuard"], "./managed-lead.ts"),
            (&["agentGlue"], "../mode/glue.ts"),
        ],
        &[],
    );
    schema(module, crate::contracts::agent::team::managed_join_host::emit, &[0, 1]);
    hook_factory(
        module,
        &[
            "createRustHost",
            "runRustTask",
            "requireTeamRuntime",
            "recordTeamTimeline",
            "createUserMessage",
            "ManagedSynthesisGuard",
        ],
    );
    surfaces(
        module,
        vec![
            Surface::new(
                "driveManagedJoin",
                &[("host", "JoinHost"), ("signal?", "AbortSignal")],
                "Promise<void>",
                "",
            )
            .bridge("", "agentGlue")
            .operation("managedJoin")
            .layout(&[Slot::Params], Some("hooks()")),
        ],
    );
}

pub(super) fn rust_input_host(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "../mode/glue.ts"),
            (&["messageContent"], "./common.ts"),
            (
                &["errorMessage", "failureOf", "recordEvidence"],
                "./managed-outcomes.ts",
            ),
            (&["progressActivity"], "./team-progress-internal.ts"),
            (&["recordTeamTimeline"], "./team-observation-internal.ts"),
            (&["teamSurface"], "./rust-surface.ts"),
            (&["managedTask"], "./managed-task-host.ts"),
        ],
        &[],
    );
    schema(module, crate::contracts::agent::team::rust_input_host::emit, &[0, 1]);
    hook_factory(
        module,
        &[
            "teamSurface",
            "messageContent",
            "errorMessage",
            "failureOf",
            "recordEvidence",
            "progressActivity",
            "recordTeamTimeline",
            "managedTask",
        ],
    );
    surfaces(
        module,
        vec![
            Surface::new("connectInput", &[("host", "InputHost")], "InputBinding", "")
                .bridge("", "agentGlue")
                .operation("teamInput")
                .layout(&[Slot::Params], Some("hooks()")),
        ],
    );
}

pub(super) fn approval(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["systemRandomId"], "../../platform/adapter.ts"),
            (&["detachedFrozen"], "../../primitives/index.ts"),
            (&["agentGlue"], "../mode/glue.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::tool::approval::emit);
    place(module, &parts, &[0]);
    object(module, "host", &["systemRandomId", "detachedFrozen"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "createApprovalRequest",
                &[("input", "Omit<ApprovalRequest, 'approvalRequestId' | 'providerCallId'>")],
                "ApprovalRequest",
                "request",
            )
            .bridge("", "agentGlue")
            .operation("toolApproval")
            .layout(&[Slot::Action, Slot::Params], Some("host")),
        ],
    );
    place(module, &parts, &[1]);
    surfaces(
        module,
        vec![
            Surface::new(
                "fixedApprovalBroker",
                &[("decision", "ApprovalDecision")],
                "ApprovalBroker",
                "fixed",
            )
            .bridge("", "agentGlue")
            .operation("toolApproval")
            .layout(&[Slot::Action, Slot::Params], Some("host"))
            .docs(&[
                "A broker that answers every request the same way, without asking anyone.",
                "",
                "For headless runs and tests. `deny` is a useful default for a sandbox that wants",
                "approval-requiring tools reported to the model as unavailable rather than",
                "silently executed.",
                "@param decision - the fixed answer.",
                "@returns the broker.",
            ]),
        ],
    );
    place(module, &parts, &[2]);
    surfaces(
        module,
        vec![
            Surface::new(
                "createApprovalBroker",
                &[("options = {}", "InteractiveApprovalBrokerOptions")],
                "InteractiveApprovalBroker",
                "interactive",
            )
            .bridge("", "agentGlue")
            .operation("toolApproval")
            .layout(&[Slot::Action, Slot::Params], Some("host"))
            .docs(&["Create an interactive approval broker.", "@returns the broker."]),
        ],
    );
    place(module, &parts, &[3]);
    surfaces(
        module,
        vec![
            Surface::new(
                "withApprovalPersistence",
                &[("broker", "ApprovalBroker"), ("store", "ApprovalStateStore")],
                "ApprovalBroker",
                "persist",
            )
            .bridge("", "agentGlue")
            .operation("toolApproval")
            .layout(&[Slot::Action, Slot::Params], Some("host")),
        ],
    );
}

pub(super) fn user_input(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["detachedFrozen"], "../../primitives/index.ts"),
            (&["agentGlue"], "./glue.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::mode::user_input::emit);
    place(module, &parts, &[0, 1]);
    object(module, "host", &["detachedFrozen"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "userInputResponseProblem",
                &[("questions", "readonly UserInputQuestion[]"), ("response", "unknown")],
                "string | undefined",
                "problem",
            )
            .bridge("", "agentGlue")
            .operation("userInput")
            .layout(&[Slot::Action, Slot::Params], Some("host"))
            .docs(&["Why a response fails to answer these questions, or undefined when it does."]),
        ],
    );
    place(module, &parts, &[2]);
    surfaces(module, vec![
        Surface::new("createUserInputBroker", &[("options = {}", "InteractiveUserInputBrokerOptions")], "InteractiveUserInputBroker", "interactive")
            .bridge("", "agentGlue")
            .operation("userInput")
            .layout(&[Slot::Action, Slot::Params], Some("host"))
            .docs(&["Create a broker for GUIs and CLIs that pause one tool call and resume it by id.", "The waiter is installed before listeners run, so a synchronous listener is safe."]),
        Surface::new("fixedUserInputBroker", &[("response", "UserInputResponse | ((request: UserInputRequest) => UserInputDecision | Promise<UserInputDecision>)")], "UserInputBroker", "fixed")
            .bridge("", "agentGlue")
            .operation("userInput")
            .layout(&[Slot::Action, Slot::Params], Some("host"))
            .docs(&["A headless broker useful for policy-driven runs and tests."]),
    ]);
}

pub(super) fn request_logger(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRuntime"], "../rust-runtime.ts"),
            (&["randomBytes"], "node:crypto"),
            (&["join", "resolve"], "node:path"),
            (&["ensureSafeRoot", "openExclusiveFile"], "../common/safe-filesystem.ts"),
        ],
        &[(&["ProviderWireLogger"], "./wire-logger.ts")],
    );
    crate::companions::observability_node::diagnostic_request_logger::emit_0(module);
    hooks(
        module,
        &[
            "requireRuntime",
            "resolve",
            "join",
            "ensureSafeRoot",
            "openExclusiveFile",
            "randomBytes",
        ],
    );
    surfaces(
        module,
        vec![
            Surface::new(
                "createDailyJsonlRequestLogger",
                &[("options", "DailyJsonlRequestLoggerOptions")],
                "DailyJsonlRequestLogger",
                "requestLogger",
            )
            .bridge("requireRuntime", "glue")
            .operation("nodeObservation")
            .layout(&[Slot::Action, Slot::Packed], Some("hooks"))
            .docs(&["Compatibility-shaped exact request logger hosted by the Node diagnostic capability."]),
            Surface::new(
                "combineProviderRequestLoggers",
                &[(
                    "...loggers",
                    "readonly ((record: RecordType) => Promise<void> | void)[]",
                )],
                "(record: RecordType) => Promise<void>",
                "combineLoggers",
            )
            .bridge("requireRuntime", "glue")
            .operation("nodeObservation")
            .layout(&[Slot::Action, Slot::Raw("[loggers]")], Some("hooks"))
            .type_param("RecordType extends ProviderRequestLogLike")
            .docs(&["Fan one exact request record out to independent caller-owned log sinks."]),
        ],
    );
}

pub(super) fn team_support(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "../mode/glue.ts"),
            (&["timeoutValue"], "../../platform/config.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::team::team_support::emit);
    place(module, &parts, &[0]);
    place(module, &parts, &[1]);
    hooks(module, &["timeoutValue"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "teamMemberView",
                &[("member", "AddressableMember")],
                "AgentTeamMember",
                "teamMemberView",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new("responseText", &[("response", "unknown")], "string", "responseText")
                .bridge("", "agentGlue")
                .operation("teamSupport")
                .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "responseStructured",
                &[("response", "unknown")],
                "JsonValue | undefined",
                "responseStructured",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "responseFailure",
                &[("response", "unknown")],
                "string | undefined",
                "responseFailure",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "teamToolAccess",
                &[("options", "TeamMemberAttachmentOptions")],
                "TeamToolAccess | false",
                "teamToolAccess",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "localMemberIdle",
                &[("member", "LocalMemberRuntime"), ("requested", "number")],
                "boolean",
                "localMemberIdle",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "teamTimeouts",
                &[("options", "AgentTeamOptions"), ("defaultMinWait", "number")],
                "TeamTimeouts",
                "teamTimeouts",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "routingGuidance",
                &[
                    ("coordinating", "boolean"),
                    ("member", "LocalMemberRuntime | undefined"),
                ],
                "string | undefined",
                "routingGuidance",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "recordAnsweredWake",
                &[("member", "LocalMemberRuntime")],
                "void",
                "recordAnsweredWake",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "recordWakeResponse",
                &[("member", "LocalMemberRuntime"), ("response", "unknown")],
                "string | undefined",
                "recordWakeResponse",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "answeredWake",
                &[("member", "LocalMemberRuntime")],
                "boolean",
                "answeredWake",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
            Surface::new(
                "waitToolSchema",
                &[("waitTimeoutMs", "number | undefined"), ("minWaitTimeoutMs", "number")],
                "WaitSchema",
                "waitToolSchema",
            )
            .bridge("", "agentGlue")
            .operation("teamSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks")),
        ],
    );
}

pub(super) fn a2a_server_types(module: &mut Module) {
    header(
        module,
        &[],
        &[(&["AgentSession"], "@alvin0/ai-agent-sdk-core/agent")],
        &[
            (&["RequestContext"], "@a2a-js/sdk/server"),
            (&["SdkLogger", "SupportSafeError"], "@alvin0/ai-agent-sdk-core"),
            (&["ModelRegistry"], "@alvin0/ai-agent-sdk-core"),
            (
                &["DefinedAgent", "AgentSessionOptions"],
                "@alvin0/ai-agent-sdk-core/agent",
            ),
        ],
    );
    crate::companions::a2a::server_types::emit_0(module);
}

pub(super) fn composition_agent_definition(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["bindCodeMode", "captureAgentCodeMode"],
                "../../agent/tool/code-mode.ts",
            ),
            (&["defineAgent"], "../../agent/define/definition.ts"),
            (&["ReasoningEffortId"], "../../primitives/brand.ts"),
            (
                &["compositionOptions"],
                "../../internal/rust-host/composition-values.ts",
            ),
            (
                &["requireCompositionRuntime"],
                "../../internal/rust-host/composition.ts",
            ),
            (&["objectValue", "ownData"], "../common/data.ts"),
            (
                &["captureModelTarget", "resolveAgentModel"],
                "../provider/model-selection.ts",
            ),
            (&["captureToolDefinitions"], "../../agent/tool/capture.ts"),
            (&["captureToolSources"], "../tool-source/definition.ts"),
            (&["captureNativeTools", "captureToolChoice"], "./native-tools.ts"),
            (&["captureMemoryBinding"], "../memory/definition.ts"),
            (&["captureRuntimeSkillSources"], "../skill-provider/definition.ts"),
            (
                &["captureLifecycleHookOptions", "captureRuntimeContextSections"],
                "./policy.ts",
            ),
            (&["assertAgentIdentitySnapshot"], "../identity/agent.ts"),
        ],
        &[
            (&["ExperimentalCodeModeProvider"], "../../agent/tool/code-mode.ts"),
            (&["DefinedAgent"], "../../agent/define/definition.ts"),
        ],
    );
    let parts = parts(module, crate::contracts::composition::agent::definition::emit);
    place(module, &parts, &[2, 3, 4, 5]);
    hook_factory(
        module,
        &[
            "compositionOptions",
            "captureModelTarget",
            "captureLifecycleHookOptions",
            "resolveAgentModel",
            "ReasoningEffortId",
            "captureToolDefinitions",
            "captureToolSources",
            "captureNativeTools",
            "captureToolChoice",
            "captureMemoryBinding",
            "captureRuntimeSkillSources",
            "captureRuntimeContextSections",
            "captureAgentCodeMode",
            "bindCodeMode",
            "defineAgent",
            "assertAgentIdentitySnapshot",
            "objectValue",
            "ownData",
        ],
    );
    surfaces(
        module,
        vec![
            Surface::new(
                "defineRuntimeAgentDefinition",
                &[("input", "RuntimeAgentDefinitionInput")],
                "RuntimeAgentDefinition",
                "agentAuthor",
            )
            .bridge("requireCompositionRuntime", "coreJsGlue")
            .operation("compositionHelpers")
            .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None),
            Surface::new(
                "cloneRuntimeAgentDefinition",
                &[
                    ("source", "RuntimeAgentDefinition"),
                    (
                        "overrides",
                        "Partial<Omit<RuntimeAgentDefinitionInput, 'id'>> & { readonly id: string }",
                    ),
                ],
                "RuntimeAgentDefinition",
                "agentClone",
            )
            .bridge("requireCompositionRuntime", "coreJsGlue")
            .operation("compositionHelpers")
            .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None),
            Surface::new(
                "bindRuntimeAgentDefinition",
                &[
                    ("input", "RuntimeAgentBindingInput"),
                    ("selection", "ProviderSelection"),
                    ("provider?", "ExperimentalCodeModeProvider"),
                    ("authoring = false", "boolean"),
                ],
                "BoundRuntimeAgentDefinition",
                "agentBind",
            )
            .bridge("requireCompositionRuntime", "coreJsGlue")
            .operation("compositionHelpers")
            .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None),
        ],
    );
}

pub(super) fn startup(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["compositionSteps", "requireCompositionRuntime"],
                "../internal/rust-host/composition.ts",
            ),
            (&["RuntimeResources"], "../platform/resources.ts"),
            (&["timeoutValue"], "../platform/config.ts"),
            (
                &["AgentRuntimeConstructionError", "checkPreflightAbort"],
                "./common/errors.ts",
            ),
            (&["RuntimeExporters"], "./exporter/lifecycle.ts"),
            (&["activateRuntimeProviders"], "./embedding/activation.ts"),
            (&["EmbeddingRegistry"], "./embedding/registry.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::composition::startup::emit);
    place(module, &parts, &[0, 1, 2]);
    hook_factory(
        module,
        &[
            "compositionSteps",
            "timeoutValue",
            "AgentRuntimeConstructionError",
            "checkPreflightAbort",
            "RuntimeExporters",
            "activateRuntimeProviders",
            "EmbeddingRegistry",
        ],
    );
    surfaces(module, vec![
        Surface::new("activateRuntimeCapabilities", &[("plan", "RuntimeCapabilityPlan"), ("dependencies", "CapabilityStartupDependencies"), ("options", "CapabilityStartupOptions")], "Promise<ActivatedRuntimeCapabilities>", "runtimeStartup")
            .bridge("requireCompositionRuntime", "coreJsGlue")
            .operation("compositionHelpers")
            .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None)
            .docs(&["Transactional inner startup; the composition root supplies its canonical registry, logger and resources."]),
    ]);
}

/// `export { values, <Rust type list> } from path`.
fn reexport(module: &mut Module, values: &[&str], types: Option<&str>, path: &str) {
    module.line("export {");
    for value in values {
        module.line(&format!("  {value},"));
    }
    if let Some(types) = types {
        for line in types.lines() {
            module.line(line);
        }
    }
    module.line(&format!("}} from {}", quote(path)));
}

pub(super) fn node_index(module: &mut Module) {
    use crate::companions::observability_node::index as types;
    let groups: [(&[&str], fn(&mut Module), &str); 4] = [
        (
            &[
                "JsonlObservationJournalExporter",
                "jsonlObservationExporter",
                "recoverRuntimeObservationJournal",
                "recoverJournal",
            ],
            types::emit_0,
            "./journal-export.ts",
        ),
        (&["createDiagnosticWireLogger"], types::emit_1, "./diagnostic.ts"),
        (
            &["combineProviderRequestLoggers", "createDailyJsonlRequestLogger"],
            types::emit_2,
            "./diagnostic.ts",
        ),
        (
            &[
                "installNodeObservabilityLifecycle",
                "NODE_OBSERVATION_ERROR_CODES",
                "NodeObservationError",
            ],
            types::emit_3,
            "./journal-export.ts",
        ),
    ];
    for (values, emit, path) in groups {
        let mut list = Module::default();
        emit(&mut list);
        reexport(module, values, Some(&list.finish()), path);
    }
}

pub(super) fn team_index(module: &mut Module) {
    let parts = parts(module, crate::contracts::agent::team::index::emit);
    link(module, true, &[Value("AgentTeam")], "./team.ts");
    link(module, true, &[Value("DEFAULT_MIN_WAIT_TIMEOUT_MS")], "./common.ts");
    let controls = [
        Value("buildDelegationStrategy"),
        Value("DELEGATION_STRATEGY"),
        Value("MANAGED_DELEGATION_RUNTIME"),
    ];
    link(module, true, &controls, "./managed-controls.ts");
    link(
        module,
        true,
        &[Value("filterToolsByDepth")],
        "./managed-capabilities.ts",
    );
    place(module, &parts, &[0]);
    reexport(
        module,
        &["DefinedAgentTeam", "createDefinedAgentTeam"],
        Some(&parts[1]),
        "./composed.ts",
    );
    let managed = [
        "ManagedAgentTeam",
        "createManagedAgentTeam",
        "DEFAULT_SPAWN_SETUP_TIMEOUT_MS",
        "DEFAULT_WORKER_CLOSE_TIMEOUT_MS",
        "completedHistoryPrefix",
    ];
    reexport(module, &managed, Some(&parts[2]), "./managed.ts");
    place(module, &parts, &[3]);
    let features: Vec<_> = team_features::MANAGED_TEAM_FEATURES
        .iter()
        .map(|(name, on)| format!("{name}: {on}"))
        .collect();
    module.line(&format!(
        "export const MANAGED_TEAM_FEATURES = Object.freeze({{ {} }} as const)",
        features.join(", ")
    ));
    link(module, true, &[Value("managedAgentRolePresets")], "./managed-roles.ts");
    place(module, &parts, &[4]);
}

/// `Object.freeze({ KEY: 'code', ... })` from a Rust code table; a non-empty note documents its member.
fn code_strings(module: &mut Module, name: &str, rows: &[(&str, &str, &str)]) {
    module.line(&format!("export const {name} = Object.freeze({{"));
    for (key, code, note) in rows {
        if !note.is_empty() {
            module.line(&format!("  /** {note} */"));
        }
        module.line(&format!("  {key}: {},", quote(code)));
    }
    module.line("})");
}

fn grant(name: &'static str, params: super::a2a::Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("nestedGrant")
        .layout(&[Slot::Action, Slot::Params], Some("host"))
}

pub(super) fn nested(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["isModeControl"], "../mode/control-tools.ts"),
            (
                &["captureAllow", "grantConstraints", "inheritedHidden"],
                "./program-grant.ts",
            ),
            (&["agentGlue"], "../mode/glue.ts"),
        ],
        &[(&["GrantAllow"], "./program-grant.ts")],
    );
    let parts = parts(module, crate::contracts::agent::tool::nested::emit);
    place(module, &parts, &[0, 2]);
    module.line(&format!(
        "export const MAX_PROGRAM_CALLS = {}",
        program_constants::MAX_PROGRAM_CALLS
    ));
    object(
        module,
        "host",
        &["isModeControl", "captureAllow", "grantConstraints", "inheritedHidden"],
    );
    surfaces(module, vec![grant("programSectionId", &[("tool", "string")], "string", "section")]);
    module.line("export { captureGrantList, captureProgramGrants } from '../../internal/rust-host/run-program-capabilities.ts'");
    place(module, &parts, &[3]);
    code_strings(
        module,
        "NESTED_TOOL_ERROR_CODES",
        program_constants::NESTED_TOOL_ERROR_CODES,
    );
    module.line(
        "const portsByCall = new WeakMap<object, { port: NestedToolPort; bindSignal?: ((signal: AbortSignal) => void) | undefined }>()",
    );
    module.line("const portsByContext = new WeakMap<ToolRunContext, NestedToolPort>()");
    module.line(
        "export function attachNestedToolPort(call: object, port: NestedToolPort, bindSignal?: (signal: AbortSignal) => void): void {",
    );
    module.line("  portsByCall.set(call, { port, bindSignal })");
    module.line("}");
    module.line("export function bindNestedToolPort(call: object, context: ToolRunContext): void {");
    module.line("  const attachment = portsByCall.get(call)");
    module.line("  if (attachment === undefined) return");
    module.line("  attachment.bindSignal?.(context.signal)");
    module.line("  portsByContext.set(context, attachment.port)");
    module.line("}");
    module.line("/**");
    module.line(" * Tool side: the port the scheduler granted this call, if any.");
    module.line(" * @param context - The context the tool body received.");
    module.line(" * @returns The port, or `undefined` for every tool the host did not grant one.");
    module.line(" */");
    module.line("export function nestedToolPort(context: ToolRunContext): NestedToolPort | undefined {");
    module.line("  return portsByContext.get(context)");
    module.line("}");
}

fn stored(name: &'static str, params: super::a2a::Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("programResults")
        .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params], Some("hooks"))
}

pub(super) fn program_results(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["createOperationId"], "../../observation/context.ts"),
            (&["agentGlue"], "../mode/glue.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::tool::program_results::emit);
    place(module, &parts, &[0, 1]);
    let limits: Vec<_> = program_constants::DEFAULT_PROGRAM_RESULT_LIMITS
        .iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    module.line(&format!(
        "export const DEFAULT_PROGRAM_RESULT_LIMITS: ProgramResultLimits = Object.freeze({{ {} }})",
        limits.join(", ")
    ));
    place(module, &parts, &[2]);
    hooks(module, &["createOperationId"]);
    comment(module, &["Turn-scoped store of finalized structured child results."], 0);
    let options = "{ limits?: Partial<ProgramResultLimits>; now?: () => number; newHandle?: () => string }";
    let current = ("current", "(toolName: string) => ToolDefinition | undefined");
    glue_class(
        module,
        "ProgramResultStore",
        vec![
            stored("constructor", &[("options = {}", options)], "void", "create").constructor(),
            stored("save", &[("input", "SaveInput")], "SaveResult", "save").method(),
            stored(
                "load",
                &[("handle", "string"), ("owner", "string"), current],
                "ProgramResultLoad",
                "load",
            )
            .method(),
            stored(
                "release",
                &[("handle", "string"), ("owner", "string")],
                "boolean",
                "release",
            )
            .method(),
            stored("close", &[], "void", "close").method(),
            stored("size", &[], "number", "size").getter(),
            stored("bytes", &[], "number", "bytes").getter(),
        ],
    );
}

fn worker(name: &'static str, params: super::a2a::Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("managedWorker")
        .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params], Some("hooks"))
}

pub(super) fn managed_worker_host(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "../mode/glue.ts"),
            (&["teamInternals"], "./team-internal.ts"),
            (&["managedDependencyReport"], "./managed-reports.ts"),
            (&["failureOf", "recordEvidence"], "./managed-outcomes.ts"),
            (&["agentPolicy"], "../../internal/rust-host/agent-policy.ts"),
            (&["callRustHost"], "../../internal/rust-host/callback.ts"),
            (&["withTimeout"], "./common.ts"),
            (&["managedTask"], "./managed-task-host.ts"),
        ],
        &[],
    );
    schema(
        module,
        crate::contracts::agent::team::managed_worker_host::emit,
        &[0, 1],
    );
    hooks(
        module,
        &[
            "teamInternals",
            "managedDependencyReport",
            "failureOf",
            "recordEvidence",
            "agentPolicy",
            "callRustHost",
            "withTimeout",
            "managedTask",
        ],
    );
    let runtime = ("runtime", "WorkerRuntime");
    glue_class(
        module,
        "ManagedWorkerExecution",
        vec![
            worker("constructor", &[("host", "ManagedWorkerHost")], "void", "init").constructor(),
            worker("protected beginWorker", &[runtime], "void", "beginWorker").method(),
            worker(
                "protected followWorker",
                &[runtime, ("running", "Promise<AgentResponse>")],
                "Promise<void>",
                "followWorker",
            )
            .method(),
            worker(
                "runInput",
                &[runtime, ("signal", "AbortSignal")],
                "Promise<AgentResponse>",
                "runInput",
            )
            .method(),
            worker(
                "startWorker",
                &[runtime, ("setupSignal?", "AbortSignal")],
                "Promise<void>",
                "startWorker",
            )
            .method(),
        ],
    );
}

/// A class member that hands its parameters to `target.method`; a `get` member reads the property.
struct Via<'a> {
    name: &'static str,
    params: Params<'a>,
    result: &'static str,
    method: &'static str,
    docs: Option<&'static str>,
    args: Option<&'static str>,
}

const fn via<'a>(name: &'static str, params: Params<'a>, result: &'static str, method: &'static str) -> Via<'a> {
    Via {
        name,
        params,
        result,
        method,
        docs: None,
        args: None,
    }
}

impl Via<'_> {
    const fn doc(mut self, docs: &'static str) -> Self {
        self.docs = Some(docs);
        self
    }

    /// Hand `args` to the target instead of the parameters in order.
    const fn packed(mut self, args: &'static str) -> Self {
        self.args = Some(args);
        self
    }
}

fn delegate(module: &mut Module, target: &str, members: &[Via<'_>]) {
    for Via {
        name,
        params,
        result,
        method,
        docs,
        args: packed,
    } in members
    {
        let rendered: Vec<String> = params
            .iter()
            .map(|(param, ty)| match param.split_once(" = ") {
                Some((param, default)) => format!("{param}: {ty} = {default}"),
                None => format!("{param}: {ty}"),
            })
            .collect();
        let args: Vec<&str> = params
            .iter()
            .map(|(param, _)| param.split(" = ").next().unwrap_or(param).trim_end_matches('?'))
            .collect();
        let annotation = if result.is_empty() {
            String::new()
        } else {
            format!(": {result}")
        };
        if let Some(docs) = docs {
            module.line(&format!("  /** {docs} */"));
        }
        let (head, body) = if name.split(' ').any(|word| word == "get") {
            (format!("{name}(){annotation}"), format!("return {target}.{method}"))
        } else {
            let call = format!(
                "{target}.{method}({})",
                packed.map_or_else(|| args.join(", "), str::to_owned)
            );
            let body = if *result == "void" {
                call
            } else {
                format!("return {call}")
            };
            (format!("{name}({}){annotation}", rendered.join(", ")), body)
        };
        module.line(&format!("  {head} {{"));
        module.line(&format!("    {body}"));
        module.line("  }");
    }
}

fn records(name: &'static str, params: Params<'static>, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("memoryRecords")
}

pub(super) fn memory(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (
                &["admitMemorySnapshot", "createMemoryRecords"],
                "../../internal/rust-host/memory-records.ts",
            ),
        ],
        &[(&["MemoryRecords"], "../../internal/rust-host/memory-records.ts")],
    );
    let parts = parts(module, crate::contracts::agent::memory::state::emit);
    place(module, &parts, &[1, 2]);
    hooks(module, &["createMemoryRecords", "admitMemorySnapshot"]);
    const LIMITS: (&str, &str) = (
        "limits = {}",
        "Partial<Pick<AgentMemoryConfig, 'maxItems' | 'maxItemChars' | 'maxStoredChars'>>",
    );
    const SEED: (&str, &str) = ("seed = []", "readonly AgentMemorySeed[]");
    module.line("export class AgentMemory {");
    module.line("  private declare readonly records: MemoryRecords");
    surfaces(
        module,
        vec![
            records("constructor", &[SEED, LIMITS], "void", "construct")
                .layout(
                    &[Slot::Action, Slot::Raw("this"), Slot::Raw("[seed, limits, hooks]")],
                    None,
                )
                .constructor(),
            records(
                "static fromSnapshot",
                &[("snapshot", "AgentMemorySnapshot"), LIMITS],
                "AgentMemory",
                "fromSnapshot",
            )
            .layout(
                &[
                    Slot::Action,
                    Slot::Raw("AgentMemory"),
                    Slot::Raw("[snapshot, limits, hooks]"),
                ],
                None,
            )
            .method(),
        ],
    );
    delegate(
        module,
        "this.records",
        &[
            via("remember", &[("input", "AgentMemorySeed")], "AgentMemoryItem", "store")
                .doc("Add or update one stable memory item. Supplying the same id is an upsert."),
            via("forget", &[("id", "string")], "boolean", "forget"),
            via("items", &[], "readonly AgentMemoryItem[]", "items"),
            via("snapshot", &[], "AgentMemorySnapshot", "snapshot"),
            via(
                "captureOriginalObjective",
                &[("message", "UserMessage")],
                "AgentMemoryItem | undefined",
                "capture",
            )
            .doc("Capture the first user request verbatim enough to survive every later compaction."),
            via(
                "rewriteCapturedObjective",
                &[("originals", "readonly UserMessage[]"), ("rewritten", "UserMessage")],
                "void",
                "rewrite",
            )
            .doc("@internal Keep a pending prompt's automatically captured objective in sync with its rewrite."),
            via("render", &[("maxChars = 12_000", "number")], "string", "render")
                .doc("Render bounded pinned context, ordered by importance rather than insertion accident."),
        ],
    );
    module.line("}");
    surfaces(
        module,
        vec![
            records(
                "resolveMemoryConfig",
                &[("input", "AgentMemoryConfigInput | undefined")],
                "AgentMemoryConfig",
                "config",
            )
            .layout(&[Slot::Action, Slot::Params], None),
        ],
    );
}

pub(super) fn session(module: &mut Module) {
    header(
        module,
        &[],
        &[(
            &["AgentSessionHost", "resumeAgentSession"],
            "../../internal/rust-host/agent-session.ts",
        )],
        &[],
    );
    link(
        module,
        false,
        &[
            Value("experimentalSessionRun"),
            Value("trackSessionObserver"),
            Value("experimentalSessionCompact"),
            Value("experimentalSessionStream"),
            Value("experimentalSessionHistory"),
            Value("experimentalSessionOutcome"),
            Value("experimentalSessionRunning"),
            Value("experimentalUnansweredInput"),
            Value("experimentalSessionMemory"),
            Value("experimentalInject"),
            Value("experimentalSessionSnapshot"),
            Value("restoreExperimentalSession"),
            Value("experimentalSessionIdle"),
            Value("resetExperimentalSession"),
            Value("closeExperimentalSession"),
        ],
        "../../internal/rust-host/run-engine-session.ts",
    );
    link(
        module,
        false,
        &[Value("managedSessionCatalog")],
        "../../internal/rust-host/run-team-catalog.ts",
    );
    link(
        module,
        false,
        &[Value("sessionCallConfig")],
        "./session/model-config.ts",
    );
    link(
        module,
        false,
        &[Value("runtimeSessionConfiguration")],
        "../../internal/rust-host/agent-session-runtime-binding.ts",
    );
    let parts = parts(module, crate::contracts::agent::define::session::emit);
    place(module, &parts, &[0]);
    module.line("export class AgentSession {");
    place(module, &parts, &[1]);
    delegate(module, "this.lifecycle", &[via("get lifecycleScope", &[], "", "scope")]);
    place(module, &parts, &[2]);
    module.line("  activeAdditionalInstructions: string | undefined");
    delegate(
        module,
        "this.host",
        &[via(
            "private get compactor",
            &[],
            "ContextCompactor | undefined",
            "compactor",
        )],
    );
    module.line("  private readonly host = new AgentSessionHost(this, (input, invocation, instructions) =>");
    module.line("    this.createRunHandle(input, invocation, instructions))");
    let accounting = ("accounting?", "RunAccountingPort");
    module.line("  private createRunHandle(input: AgentInput | undefined, invocation: AgentInvocationOptions, instructions?: string): AgentRunHandle {");
    module.line("    return experimentalSessionStream(this, input, invocation, instructions)");
    module.line("  }");
    module.line("  constructor(definition: AgentDefinition, options: AgentSessionOptions) {");
    module.line("    this.host.initialize(definition, { ...options })");
    module.line("    void this.compactor");
    module.line("  }");
    module
        .line("  static fromSnapshot(definition: AgentDefinition, options: AgentResumeSessionOptions): AgentSession {");
    module.line("    options = { ...options }");
    module.line("    const create = (runtime: AgentSessionOptions) => new AgentSession(definition, runtime)");
    module.line("    return restoreExperimentalSession(definition, options, create)");
    module.line("      ?? resumeAgentSession(create, definition, options, session => session.host.restore(options))");
    module.line("  }");
    module.line("  get conversationId(): string { return this.currentConversationId }");
    module.line("  get history(): History { return experimentalSessionHistory(this) ?? this.currentHistory }");
    module.line("  get memory(): AgentMemory { return experimentalSessionMemory(this) ?? this.host.memory }");
    delegate(
        module,
        "this.host",
        &[via("get skills", &[], "SkillCatalog | undefined", "skills")],
    );
    module.line("  get isRunning(): boolean { return experimentalSessionRunning(this) ?? this.host.isRunning }");
    module.line("  imageRetentionStats() { return this.currentHistory.imageRetentionSnapshot() }");
    module.line(
        "  snapshot(): AgentSessionSnapshot { return experimentalSessionSnapshot(this) ?? this.host.snapshot() }",
    );
    module.line("  reset(): void {");
    module.line("    resetExperimentalSession(this)");
    module.line("    this.host.reset()");
    module.line("  }");
    module.line("  close(): Promise<void> {");
    module.line("    return closeExperimentalSession(this)?.then(() => this.host.close()) ?? this.host.close()");
    module.line("  }");
    module.line("  compact(invocation?: AgentInvocationOptions): Promise<CompactionResult | null> {");
    module.line("    return experimentalSessionCompact(this, invocation)");
    module.line("  }");
    module.line("  inject(input: AgentInput): number {");
    module.line("    return experimentalInject(this, input)");
    module.line("  }");
    delegate(
        module,
        "this.host",
        &[via(
            "observeRoundBoundary",
            &[("event", "AgentRunEvent")],
            "void",
            "observeRoundBoundary",
        )],
    );
    module.line("  hasUnansweredInput(): boolean {");
    module.line("    return experimentalUnansweredInput(this) ?? this.host.hasUnansweredInput()");
    module.line("  }");
    module.line("  lastOutcome(): AgentRunOutcome | undefined {");
    module.line("    return experimentalSessionOutcome(this) ?? this.host.lastOutcome()");
    module.line("  }");
    module.line("  whenIdle(signal?: AbortSignal): Promise<void> {");
    module.line("    return experimentalSessionIdle(this, signal) ?? this.host.whenIdle(signal)");
    module.line("  }");
    module.line("  stream(input: AgentInput, invocation?: AgentInvocationOptions): AgentRunHandle {");
    module.line("    return experimentalSessionStream(this, input, invocation)");
    module.line("  }");
    module.line("  streamPending(invocation?: AgentInvocationOptions): AgentRunHandle {");
    module.line("    return experimentalSessionStream(this, undefined, invocation)");
    module.line("  }");
    module.line("  run(input: AgentInput, invocation: AgentInvocationOptions = {}): Promise<AgentResponse> {");
    module.line("    invocation = { ...invocation }");
    module.line("    const run = experimentalSessionRun(this, input, invocation)");
    module.line("    return trackSessionObserver(this, invocation.onEvent, run)");
    module.line("  }");
    module.line("  runPending(invocation: AgentInvocationOptions = {}): Promise<AgentResponse> {");
    module.line("    invocation = { ...invocation }");
    module.line("    const run = experimentalSessionRun(this, undefined, invocation)");
    module.line("    return trackSessionObserver(this, invocation.onEvent, run)");
    module.line("  }");
    delegate(
        module,
        "this.host",
        &[via(
            "runDefinition",
            &[("invocation", "AgentInvocationOptions"), accounting],
            "AsyncIterable<AgentRunEvent>",
            "runDefinition",
        )],
    );
    module.line("  effectiveCatalog(): ToolCatalog | undefined {");
    module.line("    return managedSessionCatalog(this, this.host.effectiveCatalog())");
    module.line("  }");
    delegate(
        module,
        "this.host",
        &[via("combinedHooks", &[accounting], "TurnHooks | undefined", "combinedHooks")],
    );
    module.line("  callConfig(invocation?: AgentInvocationOptions) {");
    module.line("    return sessionCallConfig(this.definition, runtimeSessionConfiguration(this), invocation)");
    module.line("  }");
    delegate(
        module,
        "this.host",
        &[via(
            "systemInstructions",
            &[("additionalInstructions?", "string")],
            "string",
            "systemInstructions",
        )],
    );
    module.line("}");
    let binding = [Value("configureRuntimeSessionModel"), Value("streamRuntimeSession")];
    link(
        module,
        true,
        &binding,
        "../../internal/rust-host/agent-session-runtime-binding.ts",
    );
    place(module, &parts, &[3]);
}

pub(super) fn node_journal(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["lstat", "readFile", "readdir", "stat", "unlink"], "node:fs/promises"),
            (&["join"], "node:path"),
            (&["deepFreeze"], "@alvin0/ai-agent-sdk-core"),
            (
                &["atomicWriteJson", "ensureSafeRoot", "openExclusiveFile"],
                "./common/safe-filesystem.ts",
            ),
            (&["requireRuntime"], "./rust-runtime.ts"),
            (&["journalFailure"], "./journal/errors.ts"),
            (&["validObservationEvent"], "./journal/frame.ts"),
            (&["recoverJournal"], "./journal/recovery.ts"),
            (&["journalLimits"], "./journal/runtime-options.ts"),
        ],
        &[
            (
                &["ObservationBoundary", "ObservationEvent"],
                "@alvin0/ai-agent-sdk-core",
            ),
            (
                &["ExportAck", "ObservationBatch", "ObservationExporter"],
                "@alvin0/ai-agent-sdk-core/observability",
            ),
            (
                &[
                    "JournalRecoveryResult",
                    "JournalStats",
                    "JsonlObservationJournalOptions",
                ],
                "./journal/types.ts",
            ),
        ],
    );
    let types = [
        Type("JournalDurabilityMode"),
        Type("JsonlObservationJournalOptions"),
        Type("JournalRecoveryRecord"),
        Type("JournalRecoveryResult"),
        Type("JournalStats"),
    ];
    link(module, true, &types, "./journal/types.ts");
    link(module, true, &[Value("recoverJournal")], "./journal/recovery.ts");
    module.line("");
    object(
        module,
        "hooks",
        &[
            "lstat",
            "readFile",
            "readdir",
            "stat",
            "unlink",
            "join",
            "root: ensureSafeRoot",
            "recover: recoverJournal",
            "open: openExclusiveFile",
            "atomicWrite: atomicWriteJson",
            "freeze: deepFreeze",
            "failure: journalFailure",
            "limits: journalLimits",
            "validEvent: validObservationEvent",
        ],
    );
    comment(
        module,
        &["Append-only Node journal whose local durability is measured with fdatasync."],
        0,
    );
    module.line("export class JsonlObservationJournalExporter implements ObservationExporter {");
    module.line("  declare readonly id: string");
    module.line("  declare readonly supportedBoundaries: readonly ObservationBoundary[]");
    module.line("  readonly #journal: JsonlObservationJournalExporter");
    module.line("  constructor(options: JsonlObservationJournalOptions) {");
    module.line("    const runtime = requireRuntime()");
    module.line("    this.#journal = runtime.glue('advancedJournal', [options, this, runtime], { ...hooks }) as JsonlObservationJournalExporter");
    module.line("  }");
    delegate(
        module,
        "this.#journal",
        &[
            via("ready", &[], "Promise<void>", "ready"),
            via("stage", &[("event", "ObservationEvent")], "Promise<void>", "stage"),
            via(
                "export",
                &[("batch", "ObservationBatch"), ("signal", "AbortSignal")],
                "Promise<ExportAck>",
                "export",
            ),
            via(
                "acknowledgeBatch",
                &[("batchId", "string")],
                "Promise<number>",
                "acknowledgeBatch",
            ),
            via(
                "acknowledgeEvents",
                &[("eventIds", "readonly string[]")],
                "Promise<void>",
                "acknowledgeEvents",
            ),
            via("recover", &[], "Promise<JournalRecoveryResult>", "recover"),
            via("cleanup", &[], "Promise<void>", "cleanup"),
            via("stats", &[], "Promise<JournalStats>", "stats"),
            via("shutdown", &[("_signal", "AbortSignal")], "Promise<void>", "shutdown"),
        ],
    );
    module.line("}");
}

fn exposure(name: &'static str, params: Params<'static>, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("programExposure")
        .layout(&[Slot::Action, Slot::Params], Some("hooks"))
}

pub(super) fn program_exposure(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "../mode/glue.ts"),
            (
                &["grantConstraints", "inheritedHidden", "resolveGrant"],
                "./program-grant.ts",
            ),
            (&["FilteredCatalog"], "./registry.ts"),
        ],
        &[
            (
                &["NativeToolSchema", "ToolChoice", "ToolSchema"],
                "../../contract/tool.ts",
            ),
            (&["GrantAllow"], "./program-grant.ts"),
            (&["ExperimentalProgramGrant"], "./nested.ts"),
            (&["ToolCatalog"], "./registry.ts"),
        ],
    );
    module.line("");
    module.line("class LiveProgramCatalog extends FilteredCatalog {");
    module.line("  constructor(catalog: ToolCatalog, hidden: Pick<ReadonlySet<string>, 'has'>,");
    module.line("    private readonly snapshot: (forced?: string) => FilteredCatalog) {");
    module.line("    super(catalog, undefined, hidden)");
    module.line("  }");
    surfaces(
        module,
        vec![
            Surface::new(
                "override schemas",
                &[("choice?", "ToolChoice")],
                "readonly ToolSchema[]",
                "liveSchemas",
            )
            .bridge("", "agentGlue")
            .operation("programExposure")
            .layout(&[Slot::Action, Slot::Raw("this.snapshot"), Slot::Params], Some("hooks"))
            .method(),
            Surface::new("override names", &[], "readonly string[]", "names")
                .bridge("", "agentGlue")
                .operation("programExposure")
                .layout(&[Slot::Action, Slot::Raw("this.snapshot")], Some("hooks"))
                .method(),
        ],
    );
    module.line("}");
    module.line("");
    object(
        module,
        "hooks",
        &[
            "FilteredCatalog",
            "LiveProgramCatalog",
            "grantConstraints",
            "inheritedHidden",
            "resolveGrant",
        ],
    );
    const NATIVE: (&str, &str) = ("native", "readonly NativeToolSchema[]");
    surfaces(
        module,
        vec![
            exposure(
                "validateNativeAllow",
                &[("allow", "GrantAllow | undefined"), NATIVE],
                "void",
                "nativeAllow",
            ),
            exposure(
                "validateNativeGrants",
                &[("grants", "readonly ExperimentalProgramGrant[]"), NATIVE],
                "void",
                "nativeGrants",
            ),
            exposure(
                "modelToolSchemas",
                &[
                    ("catalog", "ToolCatalog | undefined"),
                    ("choice", "ToolChoice | undefined"),
                ],
                "readonly ToolSchema[]",
                "schemas",
            ),
            exposure(
                "modelToolCatalog",
                &[
                    ("catalog", "ToolCatalog | undefined"),
                    ("grants?", "readonly ExperimentalProgramGrant[]"),
                    ("choice?", "ToolChoice"),
                ],
                "ToolCatalog | undefined",
                "catalog",
            ),
        ],
    );
}

pub(super) fn project(module: &mut Module) {
    header(
        module,
        &[],
        &[(
            &["messageKinds", "readHistoryMessages", "replayHistory"],
            "../../internal/rust-host/history-batch.ts",
        )],
        &[
            (&["Message"], "../../message/index.ts"),
            (&["HistoryEntry"], "./history.ts"),
        ],
    );
    module.line("");
    module.line("export interface HistorySurfaceNode {");
    module.line("  readonly seq: number");
    module.line("  readonly message: Message");
    module.line("}");
    module.line("");
    module.line("const capturedMessages = new WeakSet<readonly Message[]>()");
    module.line("const capturedSurfaces = new WeakSet<readonly HistorySurfaceNode[]>()");
    module.line("export function isStoredHistoryMessages(messages: readonly Message[]): boolean {");
    module.line("  return capturedMessages.has(messages)");
    module.line("}");
    module.line("export function isStoredHistorySurface(surface: readonly HistorySurfaceNode[]): boolean {");
    module.line("  return capturedSurfaces.has(surface)");
    module.line("}");
    module.line("export function projectStoredMessages(entries: readonly HistoryEntry[], hasReplacement: boolean): readonly Message[] {");
    module.line("  const messages = hasReplacement ? replayHistory(entries, false) : Object.freeze(readHistoryMessages(entries, messageKinds))");
    module.line("  capturedMessages.add(messages)");
    module.line("  return messages");
    module.line("}");
    module.line("/** Rebuild the model-visible surface from an append-only history prefix. */");
    module.line("export function projectMessages(entries: readonly HistoryEntry[]): readonly Message[] {");
    module.line("  return replayHistory(entries, false)");
    module.line("}");
    module.line("/** Rebuild the model-visible surface while retaining durable log identities. */");
    module.line(
        "export function projectHistorySurface(entries: readonly HistoryEntry[]): readonly HistorySurfaceNode[] {",
    );
    module.line("  return replayHistory(entries, true)");
    module.line("}");
    module.line("export function projectStoredHistory(entries: readonly HistoryEntry[], _hasReplacement: boolean): readonly HistorySurfaceNode[] {");
    module.line("  const surface = replayHistory(entries, true)");
    module.line("  capturedSurfaces.add(surface)");
    module.line("  return surface");
    module.line("}");
}

pub(super) fn context_observations(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (&["agentTask"], "../../internal/rust-host/agent-task.ts"),
            (
                &["diagnosticLineNumbers", "reduceEvidence"],
                "../tool/evidence-reducer.ts",
            ),
        ],
        &[
            (&["Message"], "../../message/index.ts"),
            (&["BeforeStepContext"], "../loop/event-types.ts"),
            (&["OptimizerConfig"], "./context-optimizer-support.ts"),
            (&["MutableOptimizationMetrics"], "./context-optimizer-types.ts"),
        ],
    );
    hooks(module, &["agentTask", "diagnosticLineNumbers", "reduceEvidence"]);
    module.line("interface Stored { exposures: number }");
    module.line("");
    module.line("export class ObservationProjector {");
    module.line("  readonly observations = new Map<string, Stored>()");
    module.line("");
    module.line("  constructor(");
    module.line("    private readonly config: OptimizerConfig, private readonly metrics: MutableOptimizationMetrics,");
    module.line("    private readonly isDisposed: () => boolean, private readonly retrievalName: string,");
    module.line("  ) {}");
    module.line("");
    let fields = [
        Slot::Params,
        Slot::Raw("this.config"),
        Slot::Raw("this.observations"),
        Slot::Raw("this.metrics"),
        Slot::Raw("this.isDisposed"),
        Slot::Raw("this.retrievalName"),
        Slot::Raw("hooks"),
    ];
    surfaces(
        module,
        vec![
            Surface::new(
                "project",
                &[("context", "BeforeStepContext")],
                "Promise<readonly Message[]>",
                "",
            )
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("contextObservations")
            .layout(Box::leak(Box::new(fields)), None)
            .method(),
        ],
    );
    module.line("}");
}

fn skills(name: &'static str, params: Params<'static>, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("skillTools")
}

pub(super) fn skill_tools(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (&["agentTask"], "../../internal/rust-host/agent-task.ts"),
            (&["markControl"], "../tool/generated-control.ts"),
            (&["defineTool"], "../tool/definition.ts"),
        ],
        &[(&["ToolDefinition"], "../tool/definition.ts")],
    );
    let parts = parts(module, crate::contracts::agent::skill::tools::emit);
    place(module, &parts, &[1]);
    let names: Vec<String> = skill_tool_names::SKILL_TOOL_NAMES
        .iter()
        .map(|name| quote(name))
        .collect();
    module.line(&format!(
        "export const SKILL_TOOL_NAMES = Object.freeze([{}] as const)",
        names.join(", ")
    ));
    place(module, &parts, &[2]);
    hooks(module, &["agentTask", "defineTool", "markControl"]);
    const OPTIONS: (&str, &str) = ("options", "ResolvedAgentSkillOptions");
    surfaces(
        module,
        vec![
            skills(
                "resolveSkillOptions",
                &[("input", "AgentSkillOptions | undefined")],
                "ResolvedAgentSkillOptions",
                "options",
            )
            .layout(&[Slot::Action, Slot::Params], None),
            skills(
                "renderSkillCatalog",
                &[
                    ("instructions", "string"),
                    ("summaries", "readonly SkillSummary[]"),
                    OPTIONS,
                ],
                "string",
                "catalog",
            )
            .layout(&[Slot::Action, Slot::Params], None),
            skills(
                "createSkillTools",
                &[
                    ("catalog", "SkillCatalog"),
                    OPTIONS,
                    ("lookup", "() => SkillLookupOptions"),
                ],
                "readonly ToolDefinition<any>[]",
                "create",
            )
            .layout(&[Slot::Action, Slot::Params, Slot::Raw("hooks")], None),
        ],
    );
}

pub(super) fn team_progress_internal(module: &mut Module) {
    header(
        module,
        &[],
        &[(
            &["registerChannel", "getChannel", "emitActivity"],
            "./rust-progress-channel.ts",
        )],
        &[(&["TeamProgressEvent"], "./team-progress.ts")],
    );
    module.line("");
    module.line("export type ProgressActivity =");
    module.line("  | { kind: 'invocation'; member: string; signal: AbortSignal }");
    module.line("  | { kind: 'tool'; member: string; name: string; args: unknown }");
    module.line("  | { kind: 'settlement'; member: string }");
    module.line("  | { kind: 'run-end'; member: string; status: string }");
    module.line("export interface ProgressChannel {");
    module.line("  readonly signal: AbortSignal");
    module.line("  emit(event: TeamProgressEvent): boolean");
    module.line("}");
    module.line("export { registerChannel as registerProgressChannel, emitActivity as progressActivity }");
    module.line("export const progressChannel = (team: object): ProgressChannel => getChannel(team).channel");
    module
        .line("export const watchProgressActivity = (team: object, listener: (activity: ProgressActivity) => void) =>");
    module.line("  getChannel(team).watch(listener)");
    module.line("export const deliverProgressEvent = (team: object, event: TeamProgressEvent,");
    module.line("  observers: () => readonly (((event: TeamProgressEvent) => void) | undefined)[]): boolean =>");
    module.line("  getChannel(team).deliver(event, observers)");
}

pub(super) fn indexeddb_exporter(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["deepFreeze"], "@alvin0/ai-agent-sdk-core"),
            (&["requireRuntime"], "../rust-runtime.ts"),
        ],
        &[
            (
                &["ObservationBoundary", "ObservationEvent"],
                "@alvin0/ai-agent-sdk-core",
            ),
            (
                &[
                    "ExportAck",
                    "ObservationBatch",
                    "ObservationExporter",
                    "ObservationExportItem",
                ],
                "@alvin0/ai-agent-sdk-core/observability",
            ),
        ],
    );
    module.line("import * as support from './indexeddb-support.ts'");
    module.line("import * as transaction from './indexeddb-transaction.ts'");
    link(
        module,
        false,
        &[Type("IndexedDbObservationExporterOptions"), Type("BrowserQueueStats")],
        "./indexeddb-support.ts",
    );
    module.line("");
    link(
        module,
        true,
        &[
            Value("BrowserObservationError"),
            Value("BROWSER_OBSERVATION_ERROR_CODES"),
        ],
        "./indexeddb-support.ts",
    );
    let types = [
        Type("BrowserObservationErrorCode"),
        Type("IndexedDbObservationExporterOptions"),
        Type("BrowserQueueStats"),
    ];
    link(module, true, &types, "./indexeddb-support.ts");
    module.line("");
    module.line("type Exporter = Omit<IndexedDbObservationExporter, 'stage' | 'export'> & {");
    module.line("  stageItem(item: ObservationExportItem): Promise<void>");
    module.line(
        "  export(args: [IndexedDbObservationExporter, ObservationBatch], signal: AbortSignal): Promise<ExportAck>",
    );
    module.line("  exportItems(args: [IndexedDbObservationExporter, [string, string, readonly ObservationExportItem[]]], signal: AbortSignal): Promise<void>");
    module.line("}");
    object(module, "hooks", &["...support", "...transaction", "deepFreeze"]);
    module.line("");
    comment(
        module,
        &["Browser-local durable exporter backed by IndexedDB schema version 1."],
        0,
    );
    module.line("export class IndexedDbObservationExporter implements ObservationExporter {");
    module.line("  declare readonly id: string");
    module.line("  declare readonly supportedBoundaries: readonly ObservationBoundary[]");
    module.line("  readonly #exporter: Exporter");
    module.line("");
    module.line("  constructor(options: IndexedDbObservationExporterOptions = {}) {");
    module.line("    const runtime = requireRuntime()");
    module.line(
        "    this.#exporter = runtime.glue('indexedDbExporter', [options, this, runtime], { ...hooks }) as Exporter",
    );
    module.line("  }");
    module.line("");
    let signal = ("signal", "AbortSignal");
    let item = ("item", "ObservationExportItem");
    delegate(module, "this.#exporter", &[via("ready", &[], "Promise<void>", "ready")]);
    delegate(
        module,
        "this",
        &[via(
            "stage",
            &[("event", "ObservationEvent")],
            "Promise<void>",
            "stageItem",
        )],
    );
    delegate(
        module,
        "this.#exporter",
        &[
            via("protected stageItem", &[item], "Promise<void>", "stageItem"),
            via(
                "export",
                &[("batch", "ObservationBatch"), signal],
                "Promise<ExportAck>",
                "export",
            )
            .packed("[this, batch], signal"),
            via(
                "protected exportItems",
                &[
                    ("batchId", "string"),
                    ("createdAt", "string"),
                    ("items", "readonly ObservationExportItem[]"),
                    signal,
                ],
                "Promise<void>",
                "exportItems",
            )
            .packed("[this, [batchId, createdAt, items]], signal"),
            via(
                "recoverEvents",
                &[],
                "Promise<readonly ObservationEvent[]>",
                "recoverEvents",
            ),
            via(
                "acknowledgeBatch",
                &[("batchId", "string")],
                "Promise<number>",
                "acknowledgeBatch",
            ),
            via("stats", &[], "Promise<BrowserQueueStats>", "stats"),
            via("pendingBatchIds", &[], "Promise<readonly string[]>", "pendingBatchIds"),
            via("shutdown", &[("_signal", "AbortSignal")], "Promise<void>", "shutdown"),
        ],
    );
    module.line("}");
}

pub(super) fn runtime_io(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRuntime"], "../rust-runtime.ts"),
            (&["captureRuntimeJournalBatch"], "./runtime-batch.ts"),
            (&["runtimeDiskEffects", "runtimeJournalFault"], "./runtime-effects.ts"),
            (&["captureRuntimeJournalItem"], "./runtime-frame.ts"),
        ],
        &[
            (
                &[
                    "ObservationDeliveryAck",
                    "ObservationDeliveryBatch",
                    "ObservationExportItem",
                ],
                "@alvin0/ai-agent-sdk-core/observability",
            ),
            (&["Resources"], "./runtime-effects.ts"),
            (&["RuntimeJournalOptions"], "./runtime-options.ts"),
        ],
    );
    module.line("");
    module.line("interface RuntimeJournal {");
    module.line("  ready(signal: AbortSignal): Promise<void>");
    module.line("  stage(item: ObservationExportItem): Promise<void>");
    module.line("  export(batch: ObservationDeliveryBatch, signal: AbortSignal): Promise<ObservationDeliveryAck>");
    module.line("  shutdown(signal: AbortSignal): Promise<void>");
    module.line("  current(): Resources['current']");
    module.line("}");
    object(
        module,
        "hooks",
        &[
            "runtimeDiskEffects",
            "runtimeJournalFault",
            "captureBatch: captureRuntimeJournalBatch",
            "captureItem: captureRuntimeJournalItem",
        ],
    );
    module.line("");
    module.line("export class RuntimeJournalHost {");
    module.line("  private readonly runtime: RuntimeJournal");
    module.line("  protected constructor(options: RuntimeJournalOptions) {");
    module.line("    this.runtime = requireRuntime().glue('runtimeJournal', [options, requireRuntime()], { ...hooks }) as RuntimeJournal");
    module.line("  }");
    let signal = ("signal", "AbortSignal");
    delegate(
        module,
        "this.runtime",
        &[
            via("protected get current", &[], "Resources['current']", "current()"),
            via("ready", &[signal], "Promise<void>", "ready"),
            via("stage", &[("item", "ObservationExportItem")], "Promise<void>", "stage"),
            via(
                "export",
                &[("batch", "ObservationDeliveryBatch"), signal],
                "Promise<ObservationDeliveryAck>",
                "export",
            ),
            via("shutdown", &[signal], "Promise<void>", "shutdown"),
        ],
    );
    module.line("}");
}

pub(super) fn antigravity_store(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["defineCredentialStore"], "@alvin0/ai-agent-sdk-core/provider"),
            (&["accountAuthPath"], "./common/account-path.ts"),
            (
                &["authPath", "credential", "nodeGlue", "validateRevision"],
                "./common/bridge.ts",
            ),
            (
                &["validateAntigravityAuthFile"],
                "@alvin0/ai-agent-sdk-provider-antigravity",
            ),
        ],
        &[(
            &["AntigravityCredentialStore"],
            "@alvin0/ai-agent-sdk-provider-antigravity",
        )],
    );
    module.line("");
    module.line(&format!(
        "export const DEFAULT_ANTIGRAVITY_AUTH_PATH = {}",
        quote(auth_paths::DEFAULT_ANTIGRAVITY_AUTH_PATH)
    ));
    module.line(&format!(
        "export const ANTIGRAVITY_AUTH_PATH_ENV = {}",
        quote(auth_paths::ANTIGRAVITY_AUTH_PATH_ENV)
    ));
    module.line("");
    module.line("export interface AntigravityAuthPathOptions {");
    module.line("  readonly cwd?: string");
    module.line("  readonly env?: Readonly<Record<string, string | undefined>>");
    module.line("}");
    module.line("");
    const OPTIONS: (&str, &str) = ("options = {}", "AntigravityAuthPathOptions");
    surfaces(
        module,
        vec![
            Surface::new(
                "antigravityAccountAuthPath",
                &[("name", "string")],
                "string",
                "antigravity",
            )
            .bridge("", "accountAuthPath")
            .operation("antigravity")
            .layout(&[Slot::Params], None)
            .flat(),
            Surface::new(
                "resolveAntigravityAuthPath",
                &[("path?", "string"), OPTIONS],
                "string",
                "",
            )
            .bridge("", "authPath")
            .operation("antigravity")
            .layout(
                &[
                    Slot::Params,
                    Slot::Raw("ANTIGRAVITY_AUTH_PATH_ENV"),
                    Slot::Raw("DEFAULT_ANTIGRAVITY_AUTH_PATH"),
                ],
                None,
            )
            .flat(),
            Surface::new(
                "antigravityFileRevision",
                &[("path", "string"), ("signal", "AbortSignal")],
                "Promise<string | null>",
                "",
            )
            .bridge("", "credential")
            .operation("revision")
            .layout(
                &[
                    Slot::Raw("'antigravity'"),
                    Slot::Raw("path"),
                    Slot::Raw("{}"),
                    Slot::Raw("signal"),
                ],
                None,
            )
            .flat(),
        ],
    );
    module.line("");
    object(
        module,
        "hooks",
        &[
            "provider: 'antigravity'",
            "id: 'antigravity-file-credentials'",
            "plain: true",
            "resolveAuthPath: resolveAntigravityAuthPath",
            "defineCredentialStore",
            "credential",
            "validateRevision",
            "validate: validateAntigravityAuthFile",
        ],
    );
    surfaces(
        module,
        vec![
            Surface::new(
                "fileAntigravityCredentialStore",
                &[("path?", "string"), OPTIONS],
                "AntigravityCredentialStore",
                "",
            )
            .bridge("", "nodeGlue")
            .operation("authFileStore")
            .layout(&[Slot::Params, Slot::Raw("true")], Some("hooks")),
        ],
    );
}

pub(super) fn codex_browser(module: &mut Module) {
    header(
        module,
        &["Browser (authorization-code + PKCE) Codex login with a loopback callback listener."],
        &[
            (&["nodeGlue"], "./common/bridge.ts"),
            (&["browserNumber", "browserPolicy", "loopback"], "./common/loopback.ts"),
            (
                &[
                    "CODEX_BROWSER_CALLBACK_PATH",
                    "completeBrowserLogin",
                    "createBrowserAuthorization",
                ],
                "@alvin0/ai-agent-sdk-provider-codex",
            ),
        ],
        &[(
            &[
                "CodexAuthStore",
                "CodexCredentialStore",
                "CodexLoginResult",
                "CodexOAuthOptions",
            ],
            "@alvin0/ai-agent-sdk-provider-codex",
        )],
    );
    module.line("");
    crate::companions::auth_node::codex_browser::emit_0(module);
    module.line("");
    object(
        module,
        "hooks",
        &[
            "provider: 'codex'",
            "callbackPath: CODEX_BROWSER_CALLBACK_PATH",
            "browserNumber",
            "browserPolicy",
            "loopback",
            "createBrowserAuthorization",
            "completeBrowserLogin",
        ],
    );
    module.line("");
    surfaces(
        module,
        vec![
            Surface::new(
                "runBrowserLogin",
                &[
                    ("store", "CodexCredentialStore | CodexAuthStore"),
                    ("options = {}", "CodexBrowserLoginOptions"),
                    ("progress = {}", "CodexBrowserLoginProgress"),
                ],
                "Promise<CodexLoginResult>",
                "codexBrowserLogin",
            )
            .bridge("", "nodeGlue")
            .operation("authNode")
            .layout(&[Slot::Action, Slot::Packed], Some("hooks"))
            .docs(&[
                "Sign in through the browser, without device authorization: listen on",
                "`http://localhost:1455/auth/callback`, report the authorization URL, and wait",
                "for the browser to return there. Needs a browser on this machine (or a",
                "forwarded port); on a remote shell use {@link runDeviceCodeLogin} instead.",
                "Only a callback carrying this login's `state` is accepted; a `GET /cancel`",
                "from a local tool stops the wait, as it does for the Codex CLI, so a newer login",
                "can take the port (a web page in the browser cannot cancel it).",
                "@param store - where to write the credentials.",
                "@param options - issuer, client id, port, timeout, cancellation.",
                "@param progress - prompt notification for a CLI to render.",
                "@returns a summary of who signed in and where it was stored.",
            ])
            .overloads(&[
                "export function runBrowserLogin(store: CodexCredentialStore, options?: CodexBrowserLoginOptions, \
             progress?: CodexBrowserLoginProgress): Promise<CodexLoginResult>",
                "export function runBrowserLogin(store: CodexAuthStore, options?: CodexBrowserLoginOptions, \
             progress?: CodexBrowserLoginProgress): Promise<CodexLoginResult>",
            ]),
        ],
    );
}

fn mode(name: &'static str, params: Params<'static>, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation(action)
        .layout(&[Slot::Params], Some("hooks()"))
}

pub(super) fn run_agent_hooks(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["createUserMessage"], "../../message/index.ts"),
            (&["agentGlue"], "./glue.ts"),
            (&["keptAnswerOutcome"], "./run-agent-support.ts"),
            (&["MarkerTest", "matchesAnswerMarker"], "./support/marker-text.ts"),
        ],
        &[
            (&["TurnHooks"], "../loop/types.ts"),
            (&["DeepState", "RunAgentOptions"], "./run-agent.ts"),
        ],
    );
    module.line("");
    link(
        module,
        true,
        &[Value("UNVERIFIED_ANSWER_LIMIT")],
        "./run-agent-contract.ts",
    );
    module.line("");
    hook_factory(
        module,
        &[
            "createUserMessage",
            "keptOutcome: keptAnswerOutcome",
            "matchesAnswerMarker",
            "MarkerTest",
        ],
    );
    const HISTORY: (&str, &str) = ("history", "RunAgentOptions['history']");
    surfaces(
        module,
        vec![
            mode("appendOrphanMarkerPrompt", &[HISTORY], "void", "orphanPrompt"),
            mode(
                "appendSelfCheckPrompt",
                &[HISTORY, ("state", "DeepState")],
                "void",
                "checkPrompt",
            ),
            mode(
                "deepHooks",
                &[("userHooks", "TurnHooks | undefined"), HISTORY, ("state", "DeepState")],
                "TurnHooks",
                "deepHooks",
            ),
        ],
    );
}

pub(super) fn run_agent_progress(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "./glue.ts"),
            (&["completionFromResult"], "./run-agent-support.ts"),
        ],
        &[
            (
                &["AgentRunEvent", "CompletionSubmission", "DeepState", "RunAgentOptions"],
                "./run-agent.ts",
            ),
            (&["ToolCatalog"], "../tool/registry.ts"),
        ],
    );
    module.line("");
    module.line("export type AgentTurnProgress = {");
    module.line("  options: RunAgentOptions; state: DeepState; tools: ToolCatalog | undefined");
    module.line("  stepCalls: string[]; completionCandidate: CompletionSubmission | undefined");
    module.line("}");
    module.line("");
    hook_factory(module, &["completion: completionFromResult"]);
    surfaces(
        module,
        vec![mode(
            "processAgentTurnProgress",
            &[("event", "AgentRunEvent"), ("progress", "AgentTurnProgress")],
            "void",
            "progress",
        )],
    );
    module.line("");
    module.line("export const processAgentToolResult:");
    module.line("  (event: Extract<AgentRunEvent, { type: 'tool-result' }>, progress: AgentTurnProgress) => void = processAgentTurnProgress");
}

pub(super) fn quickjs_index(module: &mut Module) {
    header(
        module,
        &[],
        &[(&["executeQuickJs"], "./runtime.ts")],
        &[(&["CodeModeExecutor"], "@alvin0/ai-agent-sdk-code-mode")],
    );
    module.line("");
    module.line("export interface QuickJsExecutorObserver {");
    module.line("  /** Best-effort diagnostics; a throwing observer does not affect execution or cleanup. */");
    module.line("  workerStarted?(): void");
    module.line("  workerExited?(): void");
    module.line("}");
    module.line("");
    module.line("export interface QuickJsCodeExecutorOptions {");
    for line in [
        "/**",
        " * `async` (default): code is the body of an async function; `await` and",
        " * `Promise.all` work, children still run one at a time.",
        " * `sync`: code is the body of a synchronous function; `callTool` returns",
        " * the value directly. Standalone async arrows can await these calls.",
        " */",
        "readonly mode?: 'async' | 'sync'",
        "/**",
        " * Path or `file:` URL of `quickjs-emscripten`'s ESM entry. Defaults to the",
        " * copy this package depends on. A missing entry fails closed with",
        " * `EXECUTOR_UNAVAILABLE`.",
        " */",
        "readonly quickjsEntry?: string",
        "/** V8 old-generation cap for the worker thread hosting the WASM guest. Default 64 MB. */",
        "readonly workerHeapMb?: number",
        "/** Largest host reply (tool result) passed into the guest, in bytes. Default 256 KiB. */",
        "readonly maxReplyBytes?: number",
        "readonly observer?: QuickJsExecutorObserver",
    ] {
        module.line(&format!("  {line}"));
    }
    module.line("}");
    module.line("");
    comment(
        module,
        &[
            "Runs code in a QuickJS/WASM guest inside a Node worker. The guest has no",
            "filesystem, network, environment or module access; its only way out is the",
            "bridge. The worker itself is ordinary host code (spawned with an empty",
            "`env`) and is not a security boundary by itself.",
        ],
        0,
    );
    module.line(
        "export function createQuickJsCodeExecutor(options: QuickJsCodeExecutorOptions = {}): CodeModeExecutor {",
    );
    module.line("  return executeQuickJs(options)");
    module.line("}");
}

fn final_field(name: &'static str, params: Params<'static>, result: &'static str, slots: &'static [Slot]) -> Surface {
    Surface::new(name, params, result, "")
        .bridge("", "driveFinalField")
        .layout(slots, None)
        .flat()
        .operation("")
}

pub(super) fn final_round(module: &mut Module) {
    header(
        module,
        &[],
        &[(&["driveFinalField"], "../../../internal/rust-host/final-round.ts")],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::r#loop::turn::final_round::emit);
    place(module, &parts, &[0]);
    module.line("");
    module.line(&format!(
        "export const MAX_FREE_REQUEST_RETRIES = {}",
        request_limits::MAX_FREE_REQUEST_RETRIES
    ));
    module.line("");
    place(module, &parts, &[1]);
    const CTX: (&str, &str) = ("ctx", "FinalRoundContext");
    surfaces(
        module,
        vec![
            final_field(
                "retryFinalRound",
                &[CTX, ("first", "FinalRound"), ("phase", "'final' | 'forced-final'")],
                "Promise<FinalRound>",
                &[
                    Slot::Raw("ctx"),
                    Slot::Raw("'retry-final'"),
                    Slot::Raw("phase"),
                    Slot::Raw("first"),
                    Slot::Raw("undefined"),
                    Slot::Raw("'final'"),
                ],
            ),
            final_field(
                "forceAnswer",
                &[CTX, ("exhausted", "ExhaustedBudget"), ("reserveTrigger", "boolean")],
                "Promise<TurnOutcome['reason']>",
                &[
                    Slot::Raw("ctx"),
                    Slot::Raw("'force-final'"),
                    Slot::Raw("'forced-final'"),
                    Slot::Raw("undefined"),
                    Slot::Raw("{ exhausted, reserveTrigger }"),
                    Slot::Raw("'reason'"),
                ],
            ),
            final_field(
                "finalizeStructuredOutput",
                &[CTX],
                "Promise<TurnOutcome['reason']>",
                &[
                    Slot::Raw("ctx"),
                    Slot::Raw("'structured-final'"),
                    Slot::Raw("'final'"),
                    Slot::Raw("undefined"),
                    Slot::Raw("undefined"),
                    Slot::Raw("'reason'"),
                ],
            ),
        ],
    );
}

fn registry(
    name: &'static str,
    params: Params<'static>,
    result: &'static str,
    family: &'static str,
    action: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation(family)
        .layout(&[Slot::Action, Slot::Raw("registry"), Slot::Params], None)
}

pub(super) fn model_request_boundary(module: &mut Module) {
    header(
        module,
        &[],
        &[(&["requireRustRuntime"], "../../../internal/rust-runtime/index.ts")],
        &[(&["History"], "../../history/history.ts")],
    );
    module.line("");
    comment(
        module,
        &["Session bookkeeping, kept apart from user hooks and their operation ledger."],
        0,
    );
    module.line("const registry = {}");
    module.line("");
    const HISTORY: (&str, &str) = ("history", "History");
    const OBSERVER: (&str, &str) = ("observer?", "(inFlight: boolean) => void");
    const FAMILY: &str = "sessionRegistry";
    surfaces(
        module,
        vec![
            registry(
                "bindModelRequestBoundary",
                &[HISTORY, OBSERVER],
                "void",
                FAMILY,
                "bindBoundary",
            ),
            registry(
                "observeModelRequestBoundary",
                &[HISTORY, ("inFlight", "boolean")],
                "void",
                FAMILY,
                "observeBoundary",
            ),
            registry(
                "bindQueuedInput",
                &[HISTORY, ("deliver?", "() => boolean"), ("pending?", "() => boolean")],
                "void",
                FAMILY,
                "bindQueued",
            )
            .docs(&[
                "Let a session hand the loop input it is still holding when a turn would end,",
                "and let the loop ask, without taking it, whether a person's input is held.",
            ]),
            registry("hasQueuedInput", &[HISTORY], "boolean", FAMILY, "hasQueued")
                .docs(&["Whether the owning session holds input that would extend this run."]),
            registry("deliverQueuedInput", &[HISTORY], "boolean", FAMILY, "deliverQueued").docs(&[
                "Append whatever input the owning session is holding, and say whether any",
                "was. Called by the loop only when the turn is free to continue, so the",
                "input is answered in this run rather than left behind for the next one.",
            ]),
        ],
    );
}

pub(super) fn team_observation_internal(module: &mut Module) {
    module.line("/** Internal runtime bridge. Not exported from the package surface. */");
    header(
        module,
        &[],
        &[(&["requireRustRuntime"], "../../internal/rust-runtime/index.ts")],
        &[
            (&["ObservationPort"], "../../observation/index.ts"),
            (
                &["TeamObservation", "TeamObservedSessionOptions"],
                "./team-observation.ts",
            ),
            (&["TeamTimelineData"], "./team-timeline.ts"),
        ],
    );
    module.line("");
    module.line("const registry = {}");
    module.line("");
    const TEAM: (&str, &str) = ("team", "object");
    const FAMILY: &str = "teamRegistry";
    surfaces(
        module,
        vec![
            registry(
                "registerTeamObservation",
                &[TEAM, ("observation", "TeamObservation")],
                "void",
                FAMILY,
                "register",
            ),
            registry(
                "recordTeamTimeline",
                &[TEAM, ("data", "TeamTimelineData")],
                "void",
                FAMILY,
                "record",
            ),
            registry(
                "observeTeamSession",
                &[TEAM, ("member", "string"), ("options", "T")],
                "T",
                FAMILY,
                "observeSession",
            )
            .generic_bound("TeamObservedSessionOptions"),
            registry(
                "teamObservationContext",
                &[("port?", "ObservationPort")],
                "{ parentTeamId: string; depth: number } | undefined",
                FAMILY,
                "context",
            ),
        ],
    );
}

pub(super) fn program_waits(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (
                &["programWaitHost", "trackProgramActivity"],
                "../../internal/rust-host/program-waits.ts",
            ),
        ],
        &[],
    );
    module.line("");
    for line in [
        "export class ProgramWaits {",
        "  private readonly host = programWaitHost()",
        "  readonly subscribe = this.host.subscribe",
        "",
        "  static trackActivity(activity: ((person: boolean, active: boolean) => void) | undefined,",
        "    direct: boolean, waits?: ProgramWaits): () => void {",
        "    return trackProgramActivity(activity, direct, waits?.subscribe)",
        "  }",
        "",
        "  timer(remaining: number, expire: () => void): () => void { return this.host.timer(remaining, expire) }",
        "  start(): () => void { return this.host.start() }",
        "}",
        "",
        "const registry = {}",
        "",
    ] {
        module.line(line);
    }
    const FAMILY: &str = "waitRegistry";
    surfaces(
        module,
        vec![
            registry(
                "attachChildWaits",
                &[("call", "object"), ("waits", "ProgramWaits")],
                "void",
                FAMILY,
                "attach",
            ),
            registry(
                "bindChildWaits",
                &[("call", "object"), ("context", "object")],
                "void",
                FAMILY,
                "bind",
            ),
            registry(
                "startChildWait",
                &[("context", "object")],
                "(() => void) | undefined",
                FAMILY,
                "start",
            ),
        ],
    );
}

fn report_budget_surface(
    name: &'static str,
    params: Params<'static>,
    action: &'static str,
    slots: &'static [Slot],
) -> Surface {
    let result = if action == "tokens" {
        "number | undefined"
    } else {
        "number"
    };
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("reportBudget")
        .layout(slots, None)
}

pub(super) fn report_budget(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../../internal/rust-runtime/index.ts"),
            (&["isUsageReportRow"], "../../../observation/usage-report-rows.ts"),
            (&["COUNTER_KEYS"], "../../accounting/usage.ts"),
            (
                &["budgetTokenTotal", "summarizeModelCallUsage"],
                "../../accounting/ledger.ts",
            ),
        ],
        &[(&["ModelCallReport"], "../../../observation/index.ts")],
    );
    module.line("");
    hooks(
        module,
        &[
            "COUNTER_KEYS",
            "budgetTokenTotal",
            "summarizeModelCallUsage",
            "isUsageReportRow",
        ],
    );
    module.line("");
    const REPORTS: (&str, &str) = ("reports", "readonly ModelCallReport[]");
    surfaces(
        module,
        vec![
            report_budget_surface(
                "turnBudgetTokens",
                &[REPORTS],
                "tokens",
                &[Slot::Action, Slot::Raw("hooks"), Slot::Raw("reports")],
            )
            .docs(&[
                "The turn owns an append-only report list. Custom accounting ports can still return live reports.",
            ]),
            report_budget_surface(
                "reportReserve",
                &[("configured", "number"), ("maxTotalTokens", "number"), REPORTS],
                "reserve",
                &[
                    Slot::Action,
                    Slot::Raw("hooks"),
                    Slot::Raw("reports"),
                    Slot::Raw("configured"),
                    Slot::Raw("maxTotalTokens"),
                ],
            )
            .docs(&[
                "Tokens held back for the answer a spent budget forces.",
                "",
                "A fixed reserve can be smaller than one request: late in a long run every",
                "request carries the whole accumulated context, so the forced answer alone",
                "overshoots the budget and leaves nothing for its own retry or re-prompt. A",
                "transient failure there then ends a fully spent run with no answer at all.",
                "The reserve therefore covers two of the costliest requests seen so far, the",
                "answer and one more attempt, but never more than half the budget.",
            ]),
            report_budget_surface(
                "costliestRequest",
                &[REPORTS],
                "costliest",
                &[Slot::Action, Slot::Raw("hooks"), Slot::Raw("reports")],
            )
            .docs(&["Budget tokens of the costliest single request so far: what the next one will likely cost."]),
        ],
    );
}

fn core_call(name: &'static str, params: Params<'static>, result: &'static str, operation: &'static str) -> Surface {
    Surface::new(name, params, result, "")
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation(operation)
        .layout(&[Slot::Params, Slot::Raw("hooks()")], None)
}

pub(super) fn model_round(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["createRustHost", "runRustTask"],
                "../../../internal/rust-host/index.ts",
            ),
            (&["requireRustRuntime"], "../../../internal/rust-runtime/index.ts"),
            (&["createRoundContext", "requestEffects"], "./model-round-request.ts"),
            (&["streamModelRound"], "./model-round-stream.ts"),
            (&["finishModelRound"], "./model-round-result.ts"),
        ],
        &[
            (&["RoundResult"], "./types.ts"),
            (&["ModelRoundInput"], "./model-round-types.ts"),
        ],
    );
    module.line("");
    hook_factory(
        module,
        &[
            "requireRustRuntime",
            "createRustHost",
            "runRustTask",
            "createRoundContext",
            "requestEffects",
            "streamModelRound",
            "finishModelRound",
        ],
    );
    surfaces(
        module,
        vec![
            core_call(
                "modelRound",
                &[("input", "ModelRoundInput")],
                "Promise<RoundResult>",
                "modelRound",
            )
            .docs(&["Run one bounded model request, preserving hook, stream and accounting order."]),
        ],
    );
}

pub(super) fn evidence_reducer(module: &mut Module) {
    header(
        module,
        &["Extractive reduction: a small model proposes line numbers; core reconstructs exact evidence."],
        &[
            (
                &["agentPolicy", "requireAgentRuntime"],
                "../../internal/rust-host/agent-policy.ts",
            ),
            (&["agentTask"], "../../internal/rust-host/agent-task.ts"),
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::agent::tool::evidence_reducer::emit);
    place(module, &parts, &[0]);
    hook_factory(module, &["agentPolicy", "agentTask", "requireAgentRuntime"]);
    const OPTIONS: &str = "{ readonly generate: (request: { readonly system: string; readonly prompt: string; readonly signal: AbortSignal }) => Promise<string>; readonly maxInputBytes?: number; readonly maxOutputBytes?: number }";
    surfaces(
        module,
        vec![
            core_call(
                "createModelEvidenceReducer",
                &[("options", OPTIONS)],
                "EvidenceReducer",
                "evidenceModelReducer",
            )
            .docs(&["Provider-neutral bridge to a host-selected cheap model, with bounded JSON output."]),
        ],
    );
    place(module, &parts, &[1]);
    surfaces(
        module,
        vec![
            Surface::new("diagnosticLineNumbers", &[("text", "string")], "readonly number[]", "")
                .bridge("", "agentPolicy")
                .operation("evidenceLines")
                .layout(&[Slot::Params], None)
                .flat()
                .docs(&["Known diagnostic/status lines and adjacent stack context must survive reduction."]),
            core_call(
                "reduceEvidence",
                &[
                    ("input", "EvidenceReductionInput"),
                    ("reducer", "EvidenceReducer"),
                    ("requiredLines = []", "readonly number[]"),
                ],
                "Promise<EvidenceReductionResult>",
                "evidenceReduce",
            )
            .docs(&[
                "On any uncertainty, return the original. No generated prose can alter status or line references.",
            ]),
        ],
    );
}

pub(super) fn compaction_state(module: &mut Module) {
    header(
        module,
        &[],
        &[(
            &["requireRustRuntime", "rustRuntimeBackend"],
            "../../internal/rust-runtime/index.ts",
        )],
        &[(&["CompactionState"], "../../internal/rust-runtime/index.ts")],
    );
    module.line("");
    hook_factory(module, &["requireRustRuntime", "rustRuntimeBackend"]);
    surfaces(
        module,
        vec![
            core_call("createCompactionState", &[], "CompactionState", "compactionState")
                .layout(&[Slot::Raw("hooks()")], None),
        ],
    );
}

fn tool_call(
    name: &'static str,
    params: Params<'static>,
    result: &'static str,
    operation: &'static str,
    hooks: &'static str,
) -> Surface {
    Surface::new(name, params, result, "")
        .bridge("", "agentGlue")
        .operation(operation)
        .layout(&[Slot::Params], Some(hooks))
}

pub(super) fn tool_call_host(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["agentGlue"], "../mode/glue.ts"),
            (&["emitEvent"], "./tool-result-host.ts"),
        ],
        &[
            (&["prepareToolCall"], "../tool/pipeline-contract.ts"),
            (&["ProgramWaits"], "../tool/program-waits.ts"),
            (&["TraceRef"], "../trace/trace.ts"),
            (&["ToolCallHost"], "./tool-result-host.ts"),
        ],
    );
    module.line("");
    const PREPARED: &str = "ReturnType<typeof prepareToolCall>";
    surfaces(
        module,
        vec![
            tool_call(
                "withApprovalEvents",
                &[
                    ("options", "ToolCallHost"),
                    ("prepared", PREPARED),
                    ("trace", "TraceRef"),
                    ("waits?", "ProgramWaits"),
                ],
                PREPARED,
                "toolApprovalEvents",
                "{ emitEvent }",
            )
            .docs(&["Pair the broker wait with its public event and its accounting operation."]),
            tool_call(
                "raceWithSignal",
                &[("pending", "Promise<T>"), ("signal", "AbortSignal")],
                "Promise<T>",
                "toolCallRace",
                "{}",
            )
            .generic()
            .docs(&[
                "Settle with `pending`, or reject with the abort reason; the abandoned promise gets a no-op handler.",
            ]),
        ],
    );
}

fn signal_forwarders(module: &mut Module, abortable: &str) {
    for line in [
        "export function abortable<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {".to_owned(),
        format!(
            "  return requireRustRuntime().coreJsGlue('teamSignals', ['{abortable}', promise, signal]) as Promise<T>"
        ),
        "}".to_owned(),
        "".to_owned(),
        "export function combineSignals(...signals: readonly (AbortSignal | undefined)[]): AbortSignal {".to_owned(),
        "  return requireRustRuntime().coreJsGlue('teamSignals', ['combine', signals]) as AbortSignal".to_owned(),
        "}".to_owned(),
    ] {
        module.line(&line);
    }
}

pub(super) fn team_signals(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../rust-runtime/index.ts"),
            (&["createRustHost", "runRustTask"], "./index.ts"),
            (&["rehydrateTeamFault"], "./team-board.ts"),
        ],
        &[],
    );
    module.line("");
    hook_factory(
        module,
        &[
            "requireRustRuntime",
            "createRustHost",
            "runRustTask",
            "rehydrateTeamFault",
        ],
    );
    signal_forwarders(module, "abortable");
    module.line("");
    module.line("export function withTimeout<T>(promise: Promise<T>, timeout: number, message: string, code?: string): Promise<T> {");
    module.line("  return requireRustRuntime().coreJsGlue('teamSignals', ['withTimeout', promise, timeout, message, code, hooks()]) as Promise<T>");
    module.line("}");
}

pub(super) fn managed_cancellation(module: &mut Module) {
    header(
        module,
        &[],
        &[(&["requireRustRuntime"], "../../internal/rust-runtime/index.ts")],
        &[],
    );
    module.line("");
    signal_forwarders(module, "managedAbortable");
}

pub(super) fn observation_companion(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["createRustHost"], "./host.ts"),
            (&["runRustTask"], "./executor.ts"),
            (&["observationPolicy"], "./observation.ts"),
            (&["getRustRuntime"], "../rust-runtime/index.ts"),
        ],
        &[],
    );
    module.line("");
    hook_factory(
        module,
        &["getRustRuntime", "observationPolicy", "createRustHost", "runRustTask"],
    );
    comment(
        module,
        &["Installed at load, before a runtime exists; the bridge is read from whichever runtime is loaded then."],
        0,
    );
    module.line("export function installObservationCompanionBridge(adapter: object): void {");
    module.line(&format!(
        "  Object.defineProperty(adapter, Symbol.for({}), {{",
        quote(companion_key::OBSERVATION_COMPANIONS_KEY)
    ));
    module.line("    get: () => getRustRuntime()?.coreJsGlue('observationCompanions', [hooks()]),");
    module.line("  })");
    module.line("}");
}

pub(super) fn construction_errors(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["compositionPolicy"], "../../internal/rust-host/composition.ts"),
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
        ],
        &[],
    );
    let parts = parts(module, crate::contracts::composition::common::errors::emit);
    place(module, &parts, &[0]);
    module.line("");
    for line in [
        "/** Support-safe envelope: deliberately carries no raw input, exception or cause. */",
        "export class AgentRuntimeConstructionError extends Error {",
        "  readonly code = 'RUNTIME_CONSTRUCTION_FAILED' as const",
        "  readonly failureCode!: RuntimeConstructionFailureCode",
        "  readonly stage!: ConstructionFailure['stage']",
        "  readonly reason!: RuntimeConstructionFailureReason",
        "  readonly component?: RuntimeConstructionComponent",
        "  readonly conflict?: CapabilityIdentityConflict",
        "  readonly cleanup!: readonly RuntimeComponentCloseReport[]",
        "  /** Empty unless the failure came from a whole-input sweep. */",
        "  readonly aggregate!: readonly RuntimeConstructionAggregateEntry[]",
        "",
        "  constructor(failure: ConstructionFailure) {",
        "    super('Agent runtime construction did not complete')",
        "    requireRustRuntime().coreJsGlue('constructionErrors', ['init', this, failure])",
        "  }",
        "}",
        "",
    ] {
        module.line(line);
    }
    hook_factory(module, &["compositionPolicy", "AgentRuntimeConstructionError"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "invalidPreflight",
                &[
                    ("failureCode?", "RuntimeConstructionFailureCode"),
                    ("conflict?", "CapabilityIdentityConflict"),
                ],
                "AgentRuntimeConstructionError",
                "invalid",
            )
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("constructionErrors")
            .layout(
                &[Slot::Action, Slot::Raw("hooks()"), Slot::Raw("undefined"), Slot::Params],
                None,
            ),
            Surface::new(
                "checkPreflightAbort",
                &[("signal?", "AbortSignal")],
                "void",
                "checkAbort",
            )
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("constructionErrors")
            .layout(&[Slot::Action, Slot::Raw("hooks()"), Slot::Params], None),
        ],
    );
}

pub(super) fn outstanding_input(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireAgentRuntime"], "./agent-policy.ts"),
            (&["isManagedTeamNotice"], "../../agent/history/input-work.ts"),
        ],
        &[(&["Message"], "../../message/index.ts")],
    );
    module.line("");
    hook_factory(module, &["isManagedTeamNotice"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "hasOutstandingInput",
                &[("messages", "readonly Message[]")],
                "boolean",
                "",
            )
            .bridge("requireAgentRuntime", "coreJsGlue")
            .operation("outstandingInput")
            .layout(&[Slot::Params, Slot::Raw("hooks()")], None),
        ],
    );
}

pub(super) fn cli_usage(module: &mut Module) {
    header(
        module,
        &["`--usage` rendering for the Codex login CLI."],
        &[
            (&["getCodexNodeUsage"], "./codex.ts"),
            (&["nodeGlue", "policy"], "./common/bridge.ts"),
        ],
        &[(&["CodexAuthStore", "CodexUsage"], "./codex.ts")],
    );
    module.line("");
    let policy = |name: &'static str, params: Params<'static>, operation: &'static str| {
        Surface::new(name, params, "string", "")
            .bridge("", "policy")
            .operation(operation)
            .flat()
    };
    surfaces(
        module,
        vec![
            policy("formatSpan", &[("seconds", "number")], "cli.span")
                .layout(&[Slot::Raw("{ seconds }")], None)
                .docs(&["`18000` → `5h`, `604800` → `7d`, `90` → `1m`."]),
            policy(
                "renderUsage",
                &[("usage", "CodexUsage"), ("location", "string")],
                "cli.usage",
            )
            .layout(&[Slot::Raw("{ usage, location }")], None)
            .docs(&["Render a usage snapshot as the CLI prints it."]),
        ],
    );
    module.line("");
    for line in [
        "export interface ReportUsageOptions {",
        "  /** Auth issuer the account signed in with (`--issuer`), used if tokens must be refreshed. */",
        "  readonly issuer?: string | undefined",
        "  readonly fetch?: typeof globalThis.fetch",
        "}",
        "",
    ] {
        module.line(line);
    }
    hook_factory(module, &["getCodexNodeUsage", "renderUsage"]);
    surfaces(
        module,
        vec![
            Surface::new(
                "reportUsage",
                &[
                    ("store", "CodexAuthStore"),
                    ("location", "string"),
                    ("options = {}", "ReportUsageOptions"),
                ],
                "Promise<number>",
                "reportUsage",
            )
            .bridge("", "nodeGlue")
            .operation("authNode")
            .layout(&[Slot::Action, Slot::Packed], Some("hooks()"))
            .docs(&["Fetch and print the account's remaining usage; exit code 0 on success."]),
        ],
    );
}

fn activation(name: &'static str, params: Params<'static>, action: &'static str) -> Surface {
    Surface::new(name, params, "readonly ProviderRegistration[]", action)
        .bridge("requireCompositionRuntime", "coreJsGlue")
        .operation("providerActivation")
        .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None)
}

pub(super) fn provider_activation(module: &mut Module) {
    let parts = parts(module, crate::contracts::composition::provider::activation::emit);
    place(module, &parts, &[0]);
    module.line("import { installProviders, ProviderActivationHost, type ProviderActivationOptions } from './activation-host.ts'");
    module.line("import { requireCompositionRuntime } from '../../internal/rust-host/composition.ts'");
    module.line("");
    link(
        module,
        true,
        &[
            Value("asynchronous"),
            Value("closeRow"),
            Value("providerClaimError"),
            Value("providerLifecycleError"),
            Type("CleanupCode"),
        ],
        "./activation-host.ts",
    );
    module.line("");
    place(module, &parts, &[3]);
    module.line("");
    hook_factory(module, &["installProviders", "ProviderActivationHost"]);
    surfaces(
        module,
        vec![activation(
            "activateProviders",
            &[
                ("registry", "ModelRegistry"),
                ("providers", "readonly CapturedProvider[]"),
                ("logger", "SdkLogger"),
                ("options = {}", "ProviderActivationOptions"),
            ],
            "generation",
        )],
    );
}

pub(super) fn embedding_activation_host(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["installProviders", "ProviderActivationHost"],
                "../provider/activation-host.ts",
            ),
            (
                &["requireCompositionRuntime"],
                "../../internal/rust-host/composition.ts",
            ),
        ],
        &[
            (&["SdkLogger"], "../../logging/types.ts"),
            (&["ProviderActivationOptions"], "../provider/activation-host.ts"),
            (&["ProviderRegistration"], "../provider/activation.ts"),
            (&["CapturedEmbeddingProvider"], "./preflight.ts"),
            (&["EmbeddingRegistry"], "./registry.ts"),
        ],
    );
    module.line("");
    hook_factory(module, &["installProviders", "ProviderActivationHost"]);
    surfaces(
        module,
        vec![activation(
            "activateEmbeddingProviders",
            &[
                ("registry", "EmbeddingRegistry"),
                ("providers", "readonly CapturedEmbeddingProvider[]"),
                ("logger", "SdkLogger"),
                ("options = {}", "ProviderActivationOptions"),
            ],
            "embedding",
        )],
    );
}

pub(super) fn embedding_activation(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["compositionPolicy", "requireCompositionRuntime"],
                "../../internal/rust-host/composition.ts",
            ),
            (
                &["installProviders", "ProviderActivationHost"],
                "../provider/activation-host.ts",
            ),
        ],
        &[(
            &["ProviderActivationDeadlines", "ProviderRegistration"],
            "../provider/activation.ts",
        )],
    );
    let parts = parts(module, crate::contracts::composition::embedding::activation::emit);
    place(module, &parts, &[0]);
    link(
        module,
        true,
        &[Value("activateEmbeddingProviders")],
        "./activation-host.ts",
    );
    place(module, &parts, &[2]);
    place(module, &parts, &[3]);
    hook_factory(
        module,
        &["compositionPolicy", "installProviders", "ProviderActivationHost"],
    );
    surfaces(
        module,
        vec![activation(
            "activateRuntimeProviders",
            &[("input", "RuntimeProviderActivationInput")],
            "runtime",
        )],
    );
}

pub(super) fn capability_facts(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["leafPolicy"], "./leaf.ts"),
            (&["requireRustRuntime"], "../rust-runtime/index.ts"),
        ],
        &[],
    );
    module.line("");
    hook_factory(module, &["leafPolicy"]);
    for line in [
        "export function resolveNumericCapabilities<Result extends object, K extends keyof Result>(",
        "  operation: string, catalog: object, overrides: object | undefined, callback: K, fallback: Result[K],",
        "): Result {",
        "  return requireRustRuntime().coreJsGlue('numericCapabilities', [operation, catalog, overrides, callback, fallback, hooks()]) as Result",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn bounded_call(module: &mut Module) {
    header(
        module,
        &[],
        &[(
            &["compositionPolicy", "requireCompositionRuntime"],
            "../../internal/rust-host/composition.ts",
        )],
        &[(&["RuntimeResources"], "../../platform/resources.ts")],
    );
    module.line("");
    for line in [
        "type BoundaryReason = 'failed' | 'timed-out' | 'aborted'",
        "",
        "export class BoundaryFailure extends Error {",
        "  declare readonly reason: BoundaryReason",
        "  constructor(reason: BoundaryReason, safeCause?: Error) {",
        "    super(...requireCompositionRuntime().coreJsGlue('boundedCall', ['errorArgs', [safeCause]]) as [string, ErrorOptions?])",
        "    requireCompositionRuntime().coreJsGlue('boundedCall', ['init', [this, reason]])",
        "  }",
        "}",
        "",
    ] {
        module.line(line);
    }
    hook_factory(module, &["compositionPolicy", "BoundaryFailure"]);
    for line in [
        "export function atDeadline<T>(",
        "  resources: RuntimeResources, deadlineAt: number, work: (signal: AbortSignal) => T | Promise<T>,",
        "  options?: { caller?: AbortSignal | undefined; sanitizeFailure?: (error: unknown) => Error | undefined },",
        "): Promise<T> {",
        "  return requireCompositionRuntime().coreJsGlue('boundedCall', ['run', [resources, deadlineAt, work, options], hooks()]) as Promise<T>",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn dispatch_preparation(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["repeatKey"], "./repetition.ts"),
            (&["createRepeatRecovery"], "./repeat-recovery.ts"),
            (&["turnBudgetTokens"], "./report-budget.ts"),
            (&["agentPolicy"], "../../../internal/rust-host/agent-policy.ts"),
            (&["requireRustRuntime"], "../../../internal/rust-runtime/index.ts"),
        ],
        &[],
    );
    let parts = parts(
        module,
        crate::contracts::agent::r#loop::turn::dispatch_preparation::emit,
    );
    place(module, &parts, &[0]);
    place(module, &parts, &[1]);
    for line in [
        "type PreparedDispatch = Omit<Plan, 'remaining' | 'projectedCycle' | 'budgetTokens' | 'repeatedIds' | 'recovery'> & {",
        "  keys: string[]",
        "  remaining: number",
        "  projectedCycle: NonNullable<Plan['projectedCycle']> | undefined",
        "  budgetTokens: number | undefined",
        "  individuallyRepeatedCallIds: Set<string>",
        "  recoveredCallIds: Set<string>",
        "  recover: ReturnType<typeof createRepeatRecovery> | undefined",
        "}",
        "",
    ] {
        module.line(line);
    }
    hook_factory(
        module,
        &["repeatKey", "createRepeatRecovery", "turnBudgetTokens", "agentPolicy"],
    );
    for line in [
        "export function prepareDispatch(ctx: Context, round: RoundResult): PreparedDispatch {",
        "  return requireRustRuntime().coreJsGlue('prepareDispatch', [ctx, round, hooks()]) as PreparedDispatch",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn integration_evidence(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (
                &["compositionPolicy", "requireCompositionRuntime"],
                "../../internal/rust-host/composition.ts",
            ),
            (&["objectValue", "ownData"], "../common/data.ts"),
        ],
        &[
            (&["JsonObject"], "../../primitives/index.ts"),
            (&["ObservationEvent"], "../../observation/index.ts"),
        ],
    );
    module.line("");
    hook_factory(module, &["compositionPolicy", "objectValue", "ownData"]);
    for line in [
        "export function validateIntegrationEvidence(fields: Readonly<JsonObject>): boolean {",
        "  return requireCompositionRuntime().coreJsGlue('integrationEvidence', ['validate', fields, hooks()]) as boolean",
        "}",
        "",
        "export function eventHasIntegrationEvidence(event: ObservationEvent): boolean {",
        "  return requireCompositionRuntime().coreJsGlue('integrationEvidence', ['event', event, hooks()]) as boolean",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn platform_adapter(module: &mut Module) {
    link(module, false, &[Value("readClock"), Value("randomIdentifier")], "../internal/rust-host/platform-effects.ts");
    header(
        module,
        &[],
        &[(&["requireRustRuntime"], "../internal/rust-runtime/index.ts")],
        &[],
    );
    link(
        module,
        false,
        &[Value("UnsupportedRuntimeError")],
        "./unsupported-error.ts",
    );
    link(
        module,
        true,
        &[Value("UnsupportedRuntimeError")],
        "./unsupported-error.ts",
    );
    module.line("");
    for line in [
        "export interface RuntimePlatform {",
        "  monotonicNow(): number",
        "  wallNow(): number",
        "  randomHex(bytes: number): string",
        "  controller(): AbortController",
        "  after(milliseconds: number, callback: () => void): () => void",
        "}",
        "",
        "const hooks = { UnsupportedRuntimeError }",
        "const platform = <T>(action: string, input?: unknown): T =>",
        "  requireRustRuntime().coreJsGlue('platformAdapter', [action, input, hooks]) as T",
        "",
        "/** Advanced standalone entrypoints share ID generation without allocating a runtime. */",
        "export function systemRandomHex(bytes: number): string { return bytes === 8 || bytes === 16 ? randomIdentifier(bytes, false) : platform('randomHex', bytes) }",
        "export function systemRandomId(): string { return randomIdentifier(16, true) }",
        "export function systemMonotonicNow(): number { return readClock() }",
        "",
        "/** Validate and capture the Universal baseline without constructing resources or reading plugins. */",
        "export function createRuntimePlatform(host: typeof globalThis = globalThis): RuntimePlatform {",
        "  return platform('create', host)",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn tool_admission(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (&["requireToolRuntime"], "../tool/rust-tool.ts"),
        ],
        &[],
    );
    module.line("");
    for line in [
        "/**",
        " * The one owner of a step's tool-call budget.",
        " *",
        " * Every dispatch in a step — a model-issued call or a call a program makes on",
        " * the model's behalf — reserves here before authorization and confirms only",
        " * when its body actually starts. A second counter anywhere else is how a nested",
        " * caller ends up running ten bodies against a budget of three.",
        " */",
        "export interface ToolAdmission {",
        "  /**",
        "   * Reserve room for one call about to be authorized.",
        "   * @param exempt - Whether the tool is `budgetExempt`; exempt calls never spend budget.",
        "   * @returns A ticket, or `undefined` when the budget declines the call.",
        "   */",
        "  reserve(exempt: boolean): AdmissionTicket | undefined",
        "  /** Dispatched calls that spent budget; exempt tools are excluded. */",
        "  readonly budgeted: number",
        "  /** Keep the step alive while a nested call may still reach a reservation. */",
        "  retain(): () => void",
        "  /** Release the scheduling owner's reference after the step finishes. */",
        "  close(): void",
        "}",
        "",
        "/** One reservation. Exactly one of `confirm` or `release` takes effect. */",
        "export interface AdmissionTicket {",
        "  /** Whether confirming this ticket spends budget. */",
        "  readonly budgeted: boolean",
        "  /** The body is starting: the reservation becomes spent budget. */",
        "  confirm(): void",
        "  /** The call will not run: return the reservation. */",
        "  release(): void",
        "}",
        "",
        "const hooks = { requireToolRuntime }",
        "",
        "/**",
        " * @param limit - Budgeted dispatches this step may still make, or `unbounded`",
        " *   when the budget is a notice rather than a wall.",
        " * @returns A fresh admission for one step.",
        " */",
        "export function createToolAdmission(limit: number | 'unbounded'): ToolAdmission {",
        "  return requireRustRuntime().coreJsGlue('toolAdmission', [limit, hooks]) as ToolAdmission",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn team_slots(module: &mut Module) {
    header(
        module,
        &[],
        &[
            (&["requireRustRuntime"], "../../internal/rust-runtime/index.ts"),
            (&["requireTeamRuntime"], "./team-runtime.ts"),
        ],
        &[],
    );
    module.line("");
    for line in [
        "const hooks = { requireTeamRuntime }",
        "const slots = <T>(method: string, owner: object, ...input: unknown[]): T =>",
        "  requireRustRuntime().coreJsGlue('teamSlots', [method, owner, input, hooks]) as T",
        "",
        "/** Rust owns order and slot allocation. The host retains the live values. */",
        "export class TeamSlots<Key, Value> {",
        "  get size(): number { return slots('size', this) }",
        "  has(key: Key): boolean { return slots('has', this, key) }",
        "  get(key: Key): Value | undefined { return slots('get', this, key) }",
        "  set(key: Key, value: Value): void { slots('set', this, key, value) }",
        "  retain(key: Key, value: Value, limit: number): Key | undefined { return slots('retain', this, key, value, limit) }",
        "  delete(key: Key): void { slots('delete', this, key) }",
        "  keys(): readonly Key[] { return slots('keys', this) }",
        "  drain(limit: number): readonly { key: Key; value: Value }[] { return slots('drain', this, limit) }",
        "  clear(): void { slots('clear', this) }",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `observability-browser/src/rust-runtime.ts`.
pub(super) fn verbatim_observability_browser_rust_runtime(module: &mut Module) {
    for line in [
        "import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'",
        "",
        "export type Callback = (payload: unknown, signal: AbortSignal) => unknown",
        "",
        "interface Runtime {",
        "  glue(method: string, args: unknown[], hooks: object): unknown",
        "  task(",
        "    operation: string, input: unknown, callbacks: ReadonlyMap<string, Callback>, signal?: AbortSignal,",
        "  ): Promise<unknown>",
        "  borrow<T>(name: string, callback: () => T): T",
        "  policy<T>(operation: string, input: unknown, dispatch?: (kind: string, payload: unknown) => unknown): T",
        "}",
        "",
        "export function requireRuntime(): Runtime {",
        "  const key = Symbol.for('@alvin0/ai-agent-sdk/observation-companions')",
        "  const runtime = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]",
        "  if (!runtime) throw new Error('The observability-browser package requires the core Rust runtime')",
        "  return runtime",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `observability-fetch/src/rust-runtime.ts`.
pub(super) fn verbatim_observability_fetch_rust_runtime(module: &mut Module) {
    for line in [
        "import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'",
        "",
        "type Callback = (payload: unknown, signal: AbortSignal) => unknown",
        "",
        "interface Runtime {",
        "  glue(method: string, args: unknown[], hooks: object): unknown",
        "  borrow<T>(name: string, callback: () => T): T",
        "  policy<T>(operation: string, input: unknown, dispatch?: (kind: string, payload: unknown) => unknown): T",
        "  task<T>(operation: string, input: unknown, callbacks: ReadonlyMap<string, Callback>, signal?: AbortSignal): Promise<T>",
        "}",
        "",
        "export function requireRuntime(): Runtime {",
        "  const key = Symbol.for('@alvin0/ai-agent-sdk/observation-companions')",
        "  const runtime = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]",
        "  if (!runtime) throw new Error('The observability-fetch package requires the core Rust runtime')",
        "  return runtime",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `observability-otel/src/rust-runtime.ts`.
pub(super) fn verbatim_observability_otel_rust_runtime(module: &mut Module) {
    for line in [
        "import { ModelAdapter } from '@alvin0/ai-agent-sdk-core'",
        "",
        "interface Runtime {",
        "  glue(method: string, args: unknown[], hooks: object): unknown",
        "  borrow<T>(name: string, callback: () => T): T",
        "  policy<T>(operation: string, input: unknown, dispatch?: (kind: string, payload: unknown) => unknown): T",
        "}",
        "",
        "export function requireRuntime(): Runtime {",
        "  const key = Symbol.for('@alvin0/ai-agent-sdk/observation-companions')",
        "  const runtime = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]",
        "  if (!runtime) throw new Error('The observability-otel package requires the core Rust runtime')",
        "  return runtime",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `auth-node/src/copilot-cli.ts`.
pub(super) fn verbatim_auth_node_copilot_cli(module: &mut Module) {
    for line in [
        "import { nodeGlue } from './common/bridge.ts'",
        "import { cli, logger, message, progress } from './common/cli.ts'",
        "import {",
        "  COPILOT_BASE_URL, COPILOT_EDITOR_PLUGIN_VERSION, COPILOT_EDITOR_VERSION, COPILOT_DEVICE_LOGIN_WARNING,",
        "  createCopilotEndpointRouter, discoverCopilotModels, exchangeCopilotToken, fileCopilotCredentialStore,",
        "  requireGitHubToken, resolveCopilotAuthPath, resolveCopilotCatalogLimits, runCopilotDeviceLogin,",
        "} from './copilot.ts'",
        "",
        "const hooks = {",
        "  resolveCopilotAuthPath, fileCopilotCredentialStore, logger, exchangeCopilotToken, requireGitHubToken, message,",
        "  discoverCopilotModels, COPILOT_BASE_URL, COPILOT_EDITOR_VERSION, COPILOT_EDITOR_PLUGIN_VERSION,",
        "  resolveCopilotCatalogLimits,",
        "  createCopilotEndpointRouter, progress, runCopilotDeviceLogin, COPILOT_DEVICE_LOGIN_WARNING,",
        "}",
        "",
        "await cli('copilot', (flags, signal) =>",
        "  nodeGlue('authNode', ['cliEffects', ['copilot', flags, signal]], hooks) as [string, (input: any) => unknown][])",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `auth-node/src/antigravity-cli.ts`.
pub(super) fn verbatim_auth_node_antigravity_cli(module: &mut Module) {
    for line in [
        "import { nodeGlue } from './common/bridge.ts'",
        "import { cli, logger, progress } from './common/cli.ts'",
        "import {",
        "  antigravityNodeAdapter, antigravityAccountAuthPath, fileAntigravityCredentialStore,",
        "  resolveAntigravityAuthPath, runAntigravityBrowserLogin,",
        "} from './antigravity.ts'",
        "import { antigravityFileRevision } from './antigravity-store.ts'",
        "",
        "const hooks = {",
        "  antigravityAccountAuthPath, resolveAntigravityAuthPath, fileAntigravityCredentialStore, logger,",
        "  antigravityNodeAdapter,",
        "  antigravityFileRevision, runAntigravityBrowserLogin, progress,",
        "}",
        "",
        "await cli('antigravity', (flags, signal) =>",
        "  nodeGlue('authNode', ['cliEffects', ['antigravity', flags, signal]], hooks) as [string, (input: any) => unknown][])",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `auth-node/src/cli.ts`.
pub(super) fn verbatim_auth_node_cli(module: &mut Module) {
    for line in [
        "import { nodeGlue } from './common/bridge.ts'",
        "import { cli, progress, withSignals } from './common/cli.ts'",
        "import {",
        "  fileCodexAuthStore, getCodexNodeUsage, readJwtClaims, runBrowserLogin, runDeviceCodeLogin, shouldRefresh,",
        "} from './codex.ts'",
        "",
        "const hooks = { fileCodexAuthStore, readJwtClaims, shouldRefresh, getCodexNodeUsage, withSignals, progress,",
        "  runBrowserLogin, runDeviceCodeLogin }",
        "",
        "await cli('codex', (flags) =>",
        "  nodeGlue('authNode', ['cliEffects', ['codex', flags, undefined]], hooks) as [string, (input: any) => unknown][])",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `auth-node/src/antigravity-browser.ts`.
pub(super) fn verbatim_auth_node_antigravity_browser(module: &mut Module) {
    for line in [
        "/** Browser (authorization-code + PKCE) Antigravity login with a loopback callback listener. */",
        "import { AgentSdkError } from '@alvin0/ai-agent-sdk-core'",
        "import { nodeGlue } from './common/bridge.ts'",
        "import { browserNumber, browserPolicy, loopback } from './common/loopback.ts'",
        "import {",
        "  ANTIGRAVITY_BROWSER_CALLBACK_PATH,",
        "  completeAntigravityLogin, readAntigravityCredentialRevision,",
        "  createAntigravityAuthorization,",
        "  type AntigravityCredentialStore,",
        "  type AntigravityLoginResult,",
        "  type AntigravityOAuthOptions,",
        "} from '@alvin0/ai-agent-sdk-provider-antigravity'",
        "import { withAntigravityOAuthEnvironment } from './antigravity-oauth.ts'",
        "",
        "const hooks = {",
        "  provider: 'antigravity', callbackPath: ANTIGRAVITY_BROWSER_CALLBACK_PATH, AgentSdkError, browserNumber, browserPolicy,",
        "  loopback, withAntigravityOAuthEnvironment, readAntigravityCredentialRevision, createAntigravityAuthorization,",
        "  completeAntigravityLogin,",
        "}",
        "",
        "/** Settings for {@link runAntigravityBrowserLogin}. */",
        "export interface AntigravityBrowserLoginOptions extends AntigravityOAuthOptions {",
        "  /**",
        "   * Loopback port to listen on. Defaults to 51121, the port the Antigravity OAuth",
        "   * client registers; another port only works with an issuer that accepts it.",
        "   */",
        "  readonly port?: number",
        "  /** Credential revision at login start, or null if the store was empty. Defaults to reading the store. */",
        "  readonly expectedRevision?: string | null",
        "  /** Give up when no sign-in completes within this long. Defaults to 15 minutes. */",
        "  readonly timeoutMs?: number",
        "}",
        "",
        "/** Progress reported while a browser login runs. */",
        "export interface AntigravityBrowserLoginProgress {",
        "  /** The callback listener is up: show this URL and open it in the browser. */",
        "  onPrompt?: (prompt: { readonly url: string }) => void",
        "}",
        "",
        "/**",
        " * Sign in through the browser, without device authorization: listen on",
        " * `http://localhost:51121/oauth-callback`, report the authorization URL, and wait",
        " * for the browser to return there. Needs a browser on this machine or a forwarded loopback port on a remote shell.",
        " * Only a callback carrying this login's `state` is accepted; a `GET /cancel`",
        " * from a local tool stops the wait, as it does for the Antigravity CLI, so a newer login",
        " * can take the port (a web page in the browser cannot cancel it).",
        " * @param store - where to write the credentials.",
        " * @param options - issuer, client id, port, timeout, cancellation.",
        " * @param progress - prompt notification for a CLI to render.",
        " * @returns a summary of who signed in and where it was stored.",
        " */",
        "export function runAntigravityBrowserLogin(",
        "  store: AntigravityCredentialStore,",
        "  options: AntigravityBrowserLoginOptions = {},",
        "  progress: AntigravityBrowserLoginProgress = {},",
        "): Promise<AntigravityLoginResult> {",
        "  return nodeGlue('authNode', ['antigravityBrowserLogin', [store, options, progress]],",
        "    hooks) as Promise<AntigravityLoginResult>",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/loop/turn/validation.ts`.
pub(super) fn verbatim_core_agent_loop_turn_validation(module: &mut Module) {
    for line in [
        "import { agentGlue } from '../../mode/glue.ts'",
        "import type { StreamChunk } from '../../../stream/index.ts'",
        "",
        "export function validateStreamChunk(chunk: StreamChunk, maxBlockNodes: number): void {",
        "  createStreamChunkValidator(maxBlockNodes)(chunk)",
        "}",
        "",
        "export function createStreamChunkValidator(maxBlockNodes: number): (chunk: StreamChunk) => void {",
        "  return agentGlue('streamChunkValidator', [maxBlockNodes], {})",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/accounting/delivery/accounting-data.ts`.
pub(super) fn verbatim_core_agent_accounting_delivery_accounting_data(module: &mut Module) {
    for line in [
        "import type { ModelCallReport, ObservationDeliverySummary } from '../../../observation/index.ts'",
        "import { deliveryData } from './data.ts'",
        "",
        "export function deliverySummary(value: unknown): ObservationDeliverySummary { return deliveryData('delivery', value) }",
        "export function modelCall(value: unknown, runId: string, traceId: string, remainingBytes: number): ModelCallReport {",
        "  return deliveryData('modelCall', value, runId, traceId, remainingBytes)",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/mode/glue.ts`.
pub(super) fn verbatim_core_agent_mode_glue(module: &mut Module) {
    for line in [
        "import { getRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "",
        "type AgentBridge = (operation: string, args: readonly unknown[], host: object) => unknown",
        "",
        "export function agentGlue<Result>(operation: string, args: readonly unknown[], host: object): Result {",
        "  const runtime = getRustRuntime() as { agentJsBridge?: AgentBridge } | undefined",
        "  if (typeof runtime?.agentJsBridge !== 'function') {",
        "    throw new Error('@alvin0/ai-agent-sdk-core requires the Rust runtime with JavaScript agent execution')",
        "  }",
        "  return runtime.agentJsBridge(operation, args, host) as Result",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/team/team-runtime.ts`.
pub(super) fn verbatim_core_agent_team_team_runtime(module: &mut Module) {
    for line in [
        "import { getRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "",
        "export function requireTeamRuntime() {",
        "  const runtime = getRustRuntime()",
        "  if (typeof runtime?.TeamOrderedSlots !== 'function' || typeof runtime.TeamRosterState !== 'function'",
        "    || typeof runtime.TeamBoardState !== 'function' || typeof runtime.TeamReceiptState !== 'function'",
        "    || typeof runtime.teamDeadlineTask !== 'function') {",
        "    throw new Error('The @alvin0/ai-agent-sdk-core package requires the Rust runtime for agent teams')",
        "  }",
        "  return runtime",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `observability-node/src/journal/runtime-store.ts`.
pub(super) fn verbatim_observability_node_journal_runtime_store(module: &mut Module) {
    for line in [
        "import { RuntimeJournalHost } from './runtime-io.ts'",
        "import type { RuntimeJournalOptions } from './runtime-options.ts'",
        "",
        "export { recoverRuntimeJournal, type RuntimeJournalRecoveryResult } from './runtime-recovery.ts'",
        "",
        "export class RuntimeJsonlJournal extends RuntimeJournalHost {",
        "  constructor(options: RuntimeJournalOptions) { super(options) }",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `observability-node/src/journal/private-types.ts`.
pub(super) fn verbatim_observability_node_journal_private_types(module: &mut Module) {
    for line in [
        "import type { FileHandle } from 'node:fs/promises'",
        "",
        "export interface SegmentState {",
        "  readonly name: string",
        "  readonly day: string",
        "  readonly handle: FileHandle",
        "  bytes: number",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/tool/definition.ts`.
pub(super) fn verbatim_core_agent_tool_definition(module: &mut Module) {
    let parts = parts(module, crate::contracts::agent::tool::definition::emit);
    place(module, &parts, &[0]);
    for line in [
        "import { captureToolDefinition } from './capture.ts'",
        "import { agentGlue } from '../mode/glue.ts'",
        "",
        "const host = {}",
        "",
    ] {
        module.line(line);
    }
    place(module, &parts, &[1]);
    for line in [
        "/**",
        " * The default {@link ToolDefinition.render}.",
        " *",
        " * A string is passed through as-is, because a tool that returns prose meant it.",
        " * Everything else is indented JSON, which models parse reliably and humans can",
        " * read in a transcript.",
        " * @param value - the value the body returned.",
        " * @returns model-facing blocks.",
        " */",
        "export function renderJsonValue(value: JsonValue | undefined): readonly ContentBlock[] { return agentGlue('toolRender', [value], host) }",
        "/**",
        " * Author a tool with argument types inferred from `parse`.",
        " *",
        " * Returns a detached frozen execution view. Schema and method references are",
        " * captured once while method calls retain the caller object's receiver.",
        " *",
        " * ```ts",
        " * const getWeather = defineTool({",
        " *   name: 'get_weather',",
        " *   description: 'Current weather for a city.',",
        " *   parameters: {",
        " *     type: 'object',",
        " *     properties: { city: { type: 'string' } },",
        " *     required: ['city'],",
        " *   },",
        " *   parse: raw => WeatherArgs.parse(raw),",
        " *   execute: async ({ city }) => ({ tempC: await lookup(city) }),",
        " * })",
        " * ```",
        " * @param definition - the tool.",
        " * @returns a new immutable definition, typed.",
        " */",
        "export function defineTool<Args>(definition: ToolDefinition<Args>): ToolDefinition<Args> { return captureToolDefinition(definition) }",
        "/**",
        " * Decide how one call may be scheduled.",
        " *",
        " * Fail-closed on every uncertainty, including a classifier that throws: a tool",
        " * whose safety check is broken is not a tool whose safety can be assumed.",
        " * @param tool - the definition, or `undefined` for an unknown tool.",
        " * @param args - the parsed arguments.",
        " * @returns the scheduling mode.",
        " */",
        "export function executionModeOf(tool: ToolDefinition | undefined, args: unknown): ToolExecutionMode { return agentGlue('toolExecutionMode', [tool, args], host) }",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/mode/run-agent-contract.ts`.
pub(super) fn verbatim_core_agent_mode_run_agent_contract(module: &mut Module) {
    let parts = parts(module, crate::contracts::agent::mode::run_agent_contract::emit);
    place(module, &parts, &[0]);
    for line in ["import { UNCHANGED_ANSWER_MARKER } from '../loop/control-text.ts'"] {
        module.line(line);
    }
    place(module, &parts, &[1]);
    for line in [
        "import { runInlineAgentHost } from '../../internal/rust-host/run-turn-port.ts'",
        "",
        "export { AGENT_CONTROL_TOOLS } from './control-tools.ts'",
        "",
        "/**",
        " * What the model replies with, after an accepted self-check, when the answer",
        " * it already gave the user earlier in the run still stands.",
        " *",
        " * Deep modes gate on an accepted `submit_result`, so a model that answered",
        " * before checking is asked to check, then told to \"deliver the answer\"",
        " * again — even when the check found nothing to add. Without this marker that",
        " * second pass either pads an already-adequate answer or, worse, quietly",
        " * changes it while claiming to only be confirming it. `driveAgent` treats a",
        " * reply that is exactly this marker as \"no change\": the run's `text` (and,",
        " * where the earlier answer is still the history's current surface, the",
        " * transcript) keep the answer already given instead of this marker.",
        " */",
        "export { UNCHANGED_ANSWER_MARKER }",
        "",
    ] {
        module.line(line);
    }
    place(module, &parts, &[2]);
    module.line("");
    module.line("/** Changing the wording of an unsubmitted conclusion is not execution progress. */");
    module.line(&format!(
        "export const UNVERIFIED_ANSWER_LIMIT = {}",
        answer_limit::UNVERIFIED_ANSWER_LIMIT
    ));
    for line in [
        "/** Run an agent in basic, self-checking deep, or deep human-in-loop mode. */",
        "export function runAgent(options: RunAgentOptions): AsyncIterable<AgentRunEvent> { return runInlineAgentHost(options) }",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/team/rust-progress-host.ts`.
pub(super) fn verbatim_core_agent_team_rust_progress_host(module: &mut Module) {
    let parts = parts(module, crate::contracts::agent::team::rust_progress_host::emit);
    place(module, &parts, &[0]);
    for line in [
        "import { hostTimer } from '../../internal/rust-host/host.ts'",
        "import { agentGlue } from '../mode/glue.ts'",
    ] {
        module.line(line);
    }
    place(module, &parts, &[1]);
    for line in ["import { progressChannel, watchProgressActivity } from './team-progress-internal.ts'"] {
        module.line(line);
    }
    place(module, &parts, &[2]);
    for line in [
        "import { deepCloneFreeze } from './common.ts'",
        "import { teamSurface } from './rust-surface.ts'",
        "",
    ] {
        module.line(line);
    }
    place(module, &parts, &[3]);
    for line in [
        "",
        "const hooks = () => ({ hostTimer, progressChannel, watchProgressActivity, deepCloneFreeze, teamSurface })",
        "export function connectProgress(host: ProgressHost, options: false | TeamProgressOptions | undefined): ProgressBinding {",
        "  return agentGlue('teamProgress', [host, options], hooks())",
        "}",
    ] {
        module.line(line);
    }
}

/// Bindings and forwarding only: `core/src/agent/memory/compaction-config.ts`.
pub(super) fn verbatim_core_agent_memory_compaction_config(module: &mut Module) {
    let parts = parts(module, crate::contracts::agent::memory::compaction_config::emit);
    for line in [
        "/** Validated policy for automatic and manual context compaction. */",
        "import { captureCompactionConfig } from './compaction-policy.ts'",
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "",
    ] {
        module.line(line);
    }
    place(module, &parts, &[0]);
    for line in [
        "",
        "const capturedPolicies = new WeakSet<AgentCompactionConfig>()",
        "",
        "export function isCapturedCompactionConfig(policy: AgentCompactionConfig): boolean {",
        "  return requireRustRuntime().coreJsGlue('isCapturedCompactionConfig', [capturedPolicies, policy]) as boolean",
        "}",
        "",
        "export function resolveCompactionConfig(input: AgentCompactionOptions | undefined): AgentCompactionConfig {",
        "  return captureCompactionConfig(input, capturedPolicies)",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn turn_request_round(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "import { modelRound } from './model-round.ts'",
        "",
        "export interface RequestRetryState {",
        "  reconcileProgramContext?: (step: number) => Promise<void>",
        "  consecutiveFailures: number",
        "  grantedRetries: number",
        "}",
        "",
        "const hooks = () => ({ modelRound })",
        "export function requestModelRound(",
        "  state: RequestRetryState, input: Parameters<typeof modelRound>[0]",
        "): ReturnType<typeof modelRound> {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['requestRound', [state, input], hooks()]) as ReturnType<typeof modelRound>",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn turn_usage_stop(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "import type { RunAccountingPort } from '../../accounting/contracts.ts'",
        "import type { TurnEndReason } from '../types.ts'",
        "",
        "/** Maintenance and main model calls share mandatory usage policy, not token caps. */",
        "export function accountingUsageStop(accounting: RunAccountingPort | undefined): TurnEndReason | undefined {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['usageStop', [accounting], null]) as TurnEndReason | undefined",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn public_event(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { RuntimeAgentRunEvent } from './types.ts'",
        "",
        "/** A runtime event as it may leave the host: the terminal run report removed. */",
        "export type PublicRuntimeAgentRunEvent = RuntimeAgentRunEvent extends infer E",
        "  ? E extends { readonly report: unknown } ? Omit<E, 'report'> : E",
        "  : never",
        "",
        "/**",
        " * Strips the run report from the terminal `usage` and `error` events.",
        " *",
        " * The report lists every model call, tool call and usage counter of the run;",
        " * it is for the host (it stays on `handle.report` and the result). A host that",
        " * forwards events to a browser or another tenant passes them through this, so",
        " * the support-safe `error` and the `usage` totals go out without it. Every",
        " * other event is returned unchanged.",
        " */",
        "export function withoutRunReport(event: RuntimeAgentRunEvent): PublicRuntimeAgentRunEvent {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['withoutRunReport', [event], null]) as PublicRuntimeAgentRunEvent",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn turn_common(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "export { messageOf, errorCodeOf } from '../../../errors/thrown-value.ts'",
        "",
        "const helper = <T>(operation: string, input: unknown[]): T =>",
        "  requireRustRuntime().coreJsGlue('turnHelpers', [operation, input, null]) as T",
        "",
        "export function serializedBytes(value: unknown): number { return helper('serializedBytes', [value]) }",
        "export function codedRuntimeError(message: string, code: string, cause: unknown): Error & { code: string } {",
        "  return helper('codedError', [message, code, cause])",
        "}",
        "export function now(): string { return helper('now', []) }",
    ] {
        module.line(line);
    }
}

pub(super) fn tool_schema(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { JsonObject } from '../../primitives/index.ts'",
        "import { defineTool, type ToolDefinition } from './definition.ts'",
        "",
        "/** Adapt a schema library once: its JSON Schema and validator share one source. */",
        "export interface RuntimeSchema<T> {",
        "  readonly jsonSchema: JsonObject",
        "  readonly parse: (value: unknown) => T",
        "}",
        "",
        "const hooks = () => ({ defineTool })",
        "export function defineToolFromSchema<T>(",
        "  schema: RuntimeSchema<T>,",
        "  definition: Omit<ToolDefinition<T>, 'parameters' | 'parse'>,",
        "): ToolDefinition<T> {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['toolFromSchema', [schema, definition], hooks()]) as ToolDefinition<T>",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn input_work(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { Message } from '../../message/index.ts'",
        "",
        "const hooks = {}",
        "const notices = <T>(operation: string, input: unknown[]): T =>",
        "  requireRustRuntime().coreJsGlue('teamNotices', [operation, input, hooks]) as T",
        "",
        "/** Internal attribution; ordinary team sends remain delegated input. */",
        "export function managedTeamNoticeRequest<T extends object>(request: T, producer = 'managed-team'): T {",
        "  return notices('noticeRequest', [request, producer])",
        "}",
        "",
        "export function managedTeamNoticeProducer(request: object): string | undefined {",
        "  return notices('noticeProducer', [request])",
        "}",
        "",
        "/** Coordination must be read by the lead without changing the user's task. */",
        "export function isManagedTeamNotice(message: Message): boolean { return notices('isNotice', [message]) }",
    ] {
        module.line(line);
    }
}

pub(super) fn step_projection(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "import type { Message } from '../../../message/index.ts'",
        "import type { StepDecision } from '../event-types.ts'",
        "",
        "// Session maintenance may refresh the hook's context after queue delivery or",
        "// compaction. Keep that projection's input identity out of the public decision",
        "// and provider payload; otherwise a deliberately filtered input can be mistaken",
        "// for unseen late steering and reinserted by model-round.",
        "const hooks = {}",
        "",
        "export function bindStepProjectionSources<T extends StepDecision>(decision: T, messages: readonly Message[]): T {",
        "  return requireRustRuntime().coreJsGlue('teamNotices', ['bindSources', [decision, messages], hooks]) as T",
        "}",
        "",
        "export function stepProjectionSources(decision: StepDecision): ReadonlySet<Message['id']> | undefined {",
        "  return requireRustRuntime().coreJsGlue('teamNotices', ['sources', [decision], hooks]) as ReadonlySet<Message['id']> | undefined",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn accounting_binding(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { RunAccountingPort } from '../accounting/contracts.ts'",
        "",
        "const hooks = {}",
        "",
        "/** Internal session seam: compaction maintenance joins the owning run ledger. */",
        "export function bindCompactionAccounting(owner: object, accounting: RunAccountingPort | undefined): void {",
        "  requireRustRuntime().coreJsGlue('weakSlots', ['bind', owner, accounting, hooks])",
        "}",
        "",
        "export function compactionAccounting(owner: object): RunAccountingPort | undefined {",
        "  return requireRustRuntime().coreJsGlue('weakSlots', ['get', owner, undefined, hooks]) as RunAccountingPort | undefined",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn skill_provider_context(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "import { CLOSED_RUNTIME_LOGGER, type SdkLogger } from '../../../logging/types.ts'",
        "",
        "const hooks = {}",
        "",
        "export function bindSkillProviderLogger(catalog: object, logger: SdkLogger | undefined): void {",
        "  requireRustRuntime().coreJsGlue('weakSlots', ['bind', catalog, logger, hooks])",
        "}",
        "",
        "export function skillProviderLogger(catalog: object): SdkLogger {",
        "  return requireRustRuntime().coreJsGlue('weakSlots', ['get', catalog, CLOSED_RUNTIME_LOGGER, hooks]) as SdkLogger",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn mode_instructions(module: &mut Module) {
    for line in [
        "import { agentPolicy } from '../../../internal/rust-host/agent-policy.ts'",
        "import { requireRustRuntime } from '../../../internal/rust-runtime/index.ts'",
        "import type { AgentMode } from '../run-agent.ts'",
        "",
        "export function modeSystem(mode: AgentMode, canAskUser: boolean): string {",
        "  return agentPolicy('modeInstructions', { mode, canAskUser })",
        "}",
        "",
        "export function joinSystem(...parts: readonly (string | undefined)[]): string {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['joinSystem', [parts], null]) as string",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn skill_activation_policy(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { SkillResourceBase } from './definition.ts'",
        "",
        "type ResourceLocation = { readonly resourceBase?: SkillResourceBase }",
        "",
        "export function sameSkillResource(left: ResourceLocation, right: ResourceLocation): boolean {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['sameResource', [left, right], null]) as boolean",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn schedule_action(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { ToolExecutionMode } from '../tool/definition.ts'",
        "",
        "type ScheduleMode = 0 | 1 | 2",
        "",
        "export function scheduleMode(mode: ToolExecutionMode): ScheduleMode {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['scheduleMode', [mode], null]) as ScheduleMode",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn accounting_common(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import { safeErrorRecord, type SafeErrorRecord } from '../../observation/index.ts'",
        "",
        "const hooks = () => ({ safeErrorRecord })",
        "export function accountingError(message: string, code: string, cause?: unknown): SafeErrorRecord {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['accountingError', [message, code, cause], hooks()]) as SafeErrorRecord",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn testkit_copilot_exchange(module: &mut Module) {
    for line in [
        "/**",
        " * The token exchange a Copilot conformance run has to answer before any",
        " * generation request goes out.",
        " *",
        " * Every other provider in this repository authenticates with the credential it",
        " * already holds. Copilot holds a LONG-LIVED GitHub token and has to trade it for",
        " * a short-lived API token first, over a plain JSON request to a different origin",
        " * (`api.github.com`). So a scripted fetch written for the generation leg alone",
        " * never sees the request the adapter actually makes first, and the run fails on",
        " * an exchange rather than on anything the conformance contract is about.",
        " *",
        " * {@link withCopilotTokenExchange} closes that gap: it answers the exchange",
        " * locally and delegates everything else, unchanged, to the scripted fetch the",
        " * generic conformance fixture supplies. The exchange therefore never touches the",
        " * fixture's dispatch counters, which is what keeps the retry and cancellation",
        " * scenarios counting only generation attempts.",
        " *",
        " * @module ai-agent-sdk/testkit/provider/copilot/exchange",
        " */",
        "",
        "import { requireRuntime } from '../../rust-runtime.ts'",
        "import { COPILOT_CONFORMANCE_API_TOKEN } from './exchange-config.ts'",
        "",
        "export {",
        "  COPILOT_CONFORMANCE_API_TOKEN,",
        "  COPILOT_CONFORMANCE_GITHUB_TOKEN,",
        "  COPILOT_TOKEN_EXCHANGE_PATH,",
        "} from './exchange-config.ts'",
        "",
        "const hooks = () => ({ requireRuntime, token: COPILOT_CONFORMANCE_API_TOKEN })",
        "",
        "/**",
        " * Wrap a scripted fetch so the Copilot token exchange is answered locally.",
        " * @param inner - the fetch the conformance fixture scripted for generation.",
        " * @returns a fetch that answers the exchange and delegates everything else.",
        " */",
        "export function withCopilotTokenExchange(",
        "  inner: typeof globalThis.fetch,",
        "): typeof globalThis.fetch {",
        "  return (input, init) => requireRuntime().glue('copilotExchange', [inner, input, init], hooks()) as Promise<Response>",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn rust_tool_timer(module: &mut Module) {
    for line in [
        "import { createRustHost, runRustTask } from '../../internal/rust-host/index.ts'",
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import { requireToolRuntime } from './rust-tool.ts'",
        "",
        "type ScheduleTimer = (milliseconds: number, expire: () => void) => () => void",
        "",
        "const hooks = () => ({ createRustHost, runRustTask, requireToolRuntime })",
        "export function startToolTimer(",
        "  milliseconds: number,",
        "  expire: () => void,",
        "  schedule?: ScheduleTimer,",
        "): () => void {",
        "  return requireRustRuntime().coreJsGlue('startToolTimer', [milliseconds, expire, schedule, hooks()]) as () => void",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn define_instructions(module: &mut Module) {
    module.line("import { agentPolicy } from '../../internal/rust-host/agent-policy.ts'");
    module.line("import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'");
    module.line("");
    module.line(&format!(
        "export const RUN_ADDITIONAL_INSTRUCTIONS_MAX_BYTES = {}",
        instruction_constants::RUN_ADDITIONAL_INSTRUCTIONS_MAX_BYTES
    ));
    module.line(&format!(
        "export const RUN_ADDITIONAL_INSTRUCTIONS_INVALID = {}",
        quote(instruction_constants::RUN_ADDITIONAL_INSTRUCTIONS_INVALID)
    ));
    for line in [
        "",
        "const hooks = () => ({ agentPolicy })",
        "export function captureAdditionalInstructions(value: unknown): string | undefined {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['additionalInstructions', [value], hooks()]) as string | undefined",
        "}",
        "",
        "export function appendRunInstructions(system: string, overlay?: string): string {",
        "  return agentPolicy('appendInstructions', [system, overlay])",
        "}",
    ] {
        module.line(line);
    }
}

pub(super) fn tool_permission(module: &mut Module) {
    for line in [
        "import { requireRustRuntime } from '../../internal/rust-runtime/index.ts'",
        "import type { PostToolDecision } from './pipeline-contract.ts'",
        "",
        "export function matchesPostToolDecision<Kind extends 'accept' | 'replace'>(",
        "  verdict: PostToolDecision, expected: Kind,",
        "): verdict is Extract<PostToolDecision, { kind: Kind }> {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['postToolMatch', [verdict, expected], null]) as boolean",
        "}",
        "",
        "export function classifyApproval(answer: unknown): number {",
        "  return requireRustRuntime().coreJsGlue('turnHelpers', ['approval', [answer], null]) as number",
        "}",
    ] {
        module.line(line);
    }
}
