use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn team_managed_write_scopes(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[nonEmpty]] from "./managed-validation.ts");
    struct ScopeConflictCheck;
    impl Declaration for ScopeConflictCheck {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "ScopeConflictCheck",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "all",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "other",
                                optional: false,
                                rest: false,
                                ty: Type::Array(Box::new(named("string")), true),
                            }],
                            Box::new(Type::Array(Box::new(named("string")), true)),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "any",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "other",
                                optional: false,
                                rest: false,
                                ty: Type::Array(Box::new(named("string")), true),
                            }],
                            Box::new(named("boolean")),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ScopeConflictCheck>();
    emit_hooks(module, "hooks", &[Hook::Value("nonEmpty")]);
    emit_forward(
        module,
        Forward {
            name: "normalizeWriteScope",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("value", named("unknown"))],
                generic: vec![],
                result: named("string"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamWriteScopes"),
                Slot::Packet(&[Slot::Label("normalize"), Slot::Value("value")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "scopesOverlap",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("left", named("string")),
                    Parameter::required("right", named("string")),
                ],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamWriteScopes"),
                Slot::Packet(&[Slot::Label("overlap"), Slot::Value("left"), Slot::Value("right")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "prepareScopeConflicts",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required(
                    "writes",
                    Type::Array(Box::new(named("string")), true),
                )],
                generic: vec![],
                result: named("ScopeConflictCheck"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamWriteScopes"),
                Slot::Packet(&[Slot::Label("prepare"), Slot::Value("writes")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn team_team_policy(module: &mut Module) {
    ts_link!(module, type_only [[TeamWakeState]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[requireTeamRuntime]] from "./team-runtime.ts");
    emit_forward(
        module,
        Forward {
            name: "createTeamWakeState",
            docs: &[],
            signature: Signature {
                params: vec![],
                generic: vec![],
                result: named("TeamWakeState"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireTeamRuntime", "TeamWakeState"),
            construct: true,
            arguments: &[],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn team_team_result_tool(module: &mut Module) {
    ts_link!(module, mixed [[statusOnly]] from "./team-results.ts");
    ts_link!(module, type_only [[TeamToolsHost]] from "./team-tool-host.ts");
    ts_link!(module, mixed [[defineTool], [type ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, mixed [[teamSurfacePolicy as policy]] from "./rust-surface.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    struct ResultPageRequest;
    impl Declaration for ResultPageRequest {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "ResultPageRequest",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "target",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "field",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            crate::render::literal("text"),
                            crate::render::literal("structured"),
                            crate::render::literal("error"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "offset",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxBytes",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ResultPageRequest>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("statusOnly"),
            Hook::Value("defineTool"),
            Hook::Value("policy"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "resultTool",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("host", named("TeamToolsHost"))],
                generic: vec![],
                result: applied("ToolDefinition", vec![named("ResultPageRequest")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamResultTools"),
                Slot::Packet(&[Slot::Label("result"), Slot::Value("host")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn team_team_wait_operation(module: &mut Module) {
    ts_link!(module, mixed [[agentPolicy]] from "../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[statusOnly]] from "./team-results.ts");
    ts_link!(module, mixed [[timeoutValue]] from "../../platform/config.ts");
    ts_link!(module, type_only [[ToolRunContext]] from "../tool/definition.ts");
    ts_link!(module, type_only [[JsonValue]] from "../../primitives/index.ts");
    ts_link!(module, mixed [[memberName], [parseWaitTool]] from "./common.ts");
    ts_link!(module, type_only [[TeamToolsHost]] from "./team-tool-host.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("agentPolicy"),
            Hook::Value("statusOnly"),
            Hook::Value("timeoutValue"),
            Hook::Value("memberName"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "executeTeamWait",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("host", named("TeamToolsHost")),
                    Parameter::required(
                        "caller",
                        Type::Object(vec![
                            Member {
                                name: "name",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: named("string"),
                                docs: &[],
                            },
                            Member {
                                name: "sender",
                                optional: false,
                                format: MemberFormat::Mutable,
                                ty: named("string"),
                                docs: &[],
                            },
                        ]),
                    ),
                    Parameter::required("args", applied("ReturnType", vec![Type::Query("parseWaitTool")])),
                    Parameter::required("ctx", named("ToolRunContext")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("JsonValue")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("teamWait"),
                Slot::Packet(&[
                    Slot::Value("host"),
                    Slot::Value("caller"),
                    Slot::Value("args"),
                    Slot::Value("ctx"),
                ]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}
