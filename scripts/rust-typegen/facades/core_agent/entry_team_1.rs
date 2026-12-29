use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn team_managed_batch_spawn(module: &mut Module) {
    ts_link!(module, type_only [[ManagedAgentWorker]] from "./managed-types.ts");
    ts_link!(module, mixed_export [
        [driveBatchSpawn as spawnManagedBatch], [driveBatchWorker as startBatchWorker]
    ] from "./managed-batch-host.ts");
    struct BatchWorkerView;
    impl Declaration for BatchWorkerView {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "BatchWorkerView",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "target",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "status",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![
                            Type::Indexed(
                                Box::new(named("ManagedAgentWorker")),
                                Box::new(crate::render::literal("status")),
                            ),
                            crate::render::literal("queued"),
                            crate::render::literal("cancelled"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "error",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "warnings",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Array(Box::new(named("string")), true),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<BatchWorkerView>();
    struct BatchSpawnCallbacks;
    impl Declaration for BatchSpawnCallbacks {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "BatchSpawnCallbacks",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "reserved",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "targets",
                                optional: false,
                                rest: false,
                                ty: Type::Array(Box::new(named("string")), true),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "started",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "name",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "queued",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "name",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "settled",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "name",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "status",
                                    optional: false,
                                    rest: false,
                                    ty: Type::Union(vec![
                                        crate::render::literal("completed"),
                                        crate::render::literal("failed"),
                                        crate::render::literal("cancelled"),
                                    ]),
                                },
                                Argument {
                                    name: "usable",
                                    optional: false,
                                    rest: false,
                                    ty: named("boolean"),
                                },
                            ],
                            Box::new(named("void")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<BatchSpawnCallbacks>();
}

pub(super) fn team_managed_close_host(module: &mut Module) {
    ts_link!(module, mixed [[teamInternals]] from "./team-internal.ts");
    ts_link!(module, mixed [[sessionLifecycle]] from "../hooks/session.ts");
    ts_link!(module, type_only [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [[ManagedAgentWorkerStatus], [WorkerRuntime]] from "./managed-types.ts");
    ts_link!(module, type_only [[ManagedWorkerScheduling]] from "./managed-scheduling.ts");
    ts_link!(module, mixed [[recordEvidence]] from "./managed-outcomes.ts");
    ts_link!(module, mixed [[managedTask]] from "./managed-task-host.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct ManagedCloseHost;
    impl Declaration for ManagedCloseHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "ManagedCloseHost",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "team",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AgentTeam"),
                        docs: &[],
                    },
                    Member {
                        name: "scheduling",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ManagedWorkerScheduling"),
                        docs: &[],
                    },
                    Member {
                        name: "closeTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "workerRuntimes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Map", vec![named("string"), named("WorkerRuntime")]),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ManagedCloseHost>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("teamInternals"),
            Hook::Value("sessionLifecycle"),
            Hook::Value("recordEvidence"),
            Hook::Value("managedTask"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "driveManagedClose",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("runtime", named("WorkerRuntime")),
                    Parameter::required("reason", named("unknown")),
                    Parameter::required("host", named("ManagedCloseHost")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("ManagedAgentWorkerStatus")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("managedClose"),
                Slot::Packet(&[Slot::Value("runtime"), Slot::Value("reason"), Slot::Value("host")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn team_managed_close(module: &mut Module) {
    ts_link!(module, mixed_export [[driveManagedClose as closeManagedWorker]] from "./managed-close-host.ts");
}

pub(super) fn team_managed_collaboration(module: &mut Module) {
    ts_link!(module, mixed_export [[type ManagedTeamCollaboration]] from "./managed-collaboration-host.ts");
}

pub(super) fn team_managed_join(module: &mut Module) {
    ts_link!(module, mixed_export [[driveManagedJoin as joinManagedTeam]] from "./managed-join-host.ts");
}

pub(super) fn team_managed_model_tools(module: &mut Module) {
    ts_link!(module, mixed_export [
        [renderResult as renderModelResult], [leadInstructions as leanLeadInstructions], [controlTools as
       leanControlTools]
    ] from "./rust-model-tools-host.ts");
}

pub(super) fn team_managed_scheduling(module: &mut Module) {
    ts_link!(module, mixed_export [[ManagedWorkerScheduling]] from "./managed-scheduling-host.ts");
}

pub(super) fn team_managed_settlements(module: &mut Module) {
    ts_link!(module, mixed_export [[ManagedSettlements]] from "./managed-settlements-host.ts");
}

pub(super) fn team_managed_support(module: &mut Module) {
    module.module_docs(&["Internal compatibility exports for managed-team helpers."]);
    ts_link!(module, mixed_export [
        [object], [memberName], [nonEmpty], [boundedString], [positiveInteger], [stringArray], [spawnContext],
       [assertDependencyOffset]
    ] from "./managed-validation.ts");
    ts_link!(module, mixed_export [[mergeTools], [parseCloseTool], [parseSpawnTool]] from "./managed-tool-input.ts");
    ts_link!(module, mixed_export [[completedHistoryPrefix]] from "./managed-history.ts");
    ts_link!(module, mixed_export [[abortable], [combineSignals]] from "./managed-cancellation.ts");
    ts_link!(module, mixed_export [[normalizeWriteScope], [scopesOverlap]] from "./managed-write-scopes.ts");
    ts_link!(module, mixed_export [[prefixWithinBytes], [truncate]] from "./managed-report-text.ts");
    ts_link!(module, mixed_export [
        [errorMessage], [asJson], [SETTLED_WORKER_STATUS], [failureOf], [recordEvidence]
    ] from "./managed-outcomes.ts");
    ts_link!(module, mixed_export [[managedLimits], [managedRoles], [managedControlPlane]] from "./managed-options.ts");
}

pub(super) fn team_managed_worker(module: &mut Module) {
    ts_link!(module, mixed_export [[ManagedWorkerExecution]] from "./managed-worker-host.ts");
}
