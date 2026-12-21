use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[teamObservationContext]] from "./team-observation-internal.ts");
    ts_link!(module, mixed [[timeoutValue]] from "../../platform/config.ts");
    ts_link!(module, mixed [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [[ManagedAgentTeamOptions], [ManagedAgentRole]] from "./managed-types.ts");
    ts_link!(module, mixed [[positiveInteger], [spawnContext]] from "./managed-validation.ts");
    ts_link!(module, mixed [[DEFAULT_WORKER_CLOSE_TIMEOUT_MS]] from "./managed-config.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct ManagedLimits;
    impl Declaration for ManagedLimits {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "ManagedLimits",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "maxWorkers",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxQueued",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxDependencyReportBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxRetainedWorkers",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxTaskBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxSpecialtyBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "workerTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "observerTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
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
                        name: "spawnTimeoutMs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), named("undefined")]),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ManagedLimits>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Arrow,
        vec![
            Capability::Binding("AgentTeam"),
            Capability::Binding("teamObservationContext"),
            Capability::Binding("timeoutValue"),
            Capability::Binding("positiveInteger"),
            Capability::Binding("spawnContext"),
            Capability::Alias("defaultClose", "DEFAULT_WORKER_CLOSE_TIMEOUT_MS"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "managedLimits",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("ManagedAgentTeamOptions"))],
                generic: vec![],
                result: named("ManagedLimits"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("managedOptions"),
                Slot::Packet(&[Slot::Label("limits"), Slot::Value("options")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "managedRoles",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("ManagedAgentTeamOptions"))],
                generic: vec![],
                result: applied("Map", vec![named("string"), named("ManagedAgentRole")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("managedOptions"),
                Slot::Packet(&[Slot::Label("roles"), Slot::Value("options")]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "managedControlPlane",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("options", named("ManagedAgentTeamOptions")),
                    Parameter::required("maxWorkers", named("number")),
                ],
                generic: vec![],
                result: named("AgentTeam"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("managedOptions"),
                Slot::Packet(&[
                    Slot::Label("controlPlane"),
                    Slot::Value("options"),
                    Slot::Value("maxWorkers"),
                ]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "managedMaxQueued",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("options", named("ManagedAgentTeamOptions")),
                    Parameter::required("maxWorkers", named("number")),
                ],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("managedOptions"),
                Slot::Packet(&[
                    Slot::Label("maxQueued"),
                    Slot::Value("options"),
                    Slot::Value("maxWorkers"),
                ]),
                Slot::Capture("hooks", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
