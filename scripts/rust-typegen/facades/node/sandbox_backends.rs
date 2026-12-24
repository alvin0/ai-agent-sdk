use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    Module, applied, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

struct BwrapVariant;
impl Declaration for BwrapVariant {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "BwrapVariant",
            docs: &[],
            generic: vec![],
            ty: TsType::Union(vec![literal("full"), literal("restricted")]),
        }
    }
}

pub(super) fn sandbox_node_backends_bwrap(module: &mut Module) {
    link(module, false, &[Value("grantLayers")], "@alvin0/ai-agent-sdk-sandbox");
    link(
        module,
        false,
        &[
            Type("NetworkEnforcement"),
            Type("NetworkMode"),
            Type("RunnerFailureRule"),
            Type("SandboxPolicy"),
            Type("WritableRootOptions"),
        ],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(module, false, &[Value("readdir")], "node:fs/promises");
    link(module, false, &[Value("dirname")], "node:path");
    link(module, false, &[Value("sandboxGlue")], "../internal/bridge.ts");
    link(
        module,
        false,
        &[Value("isDirectory"), Value("nodePathResolver")],
        "../fs/resolver.ts",
    );
    runtime_constant(
        module,
        "BWRAP_PROGRAM",
        Some(literal("bwrap")),
        Dispatch {
            entry: "sandboxGlue",
            operation: "bwrapProgram",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    module.item::<BwrapVariant>();
    module.module_docs(&[]);
    module.line(&format!(
        "export const BWRAP_STATUS_FD = {}",
        super::sandbox_defaults::BWRAP_STATUS_FD
    ));
    runtime_constant(
        module,
        "BWRAP_DENIAL_SIGNATURES",
        Some(TsType::Array(Box::new(named("string")), true)),
        Dispatch {
            entry: "sandboxGlue",
            operation: "bwrapDenialSignatures",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    runtime_constant(
        module,
        "BWRAP_RUNNER_FAILURE_RULES",
        Some(TsType::Array(Box::new(named("RunnerFailureRule")), true)),
        Dispatch {
            entry: "sandboxGlue",
            operation: "bwrapFailureRules",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    hooks(
        module,
        "effects",
        &vec![
            Capability::Binding("grantLayers"),
            Capability::Binding("dirname"),
            Capability::Binding("isDirectory"),
            Capability::SpreadCall("nodePathResolver"),
            Capability::Alias("isReadableDirectory", "readdir"),
        ],
    );
    Forward {
        name: "bwrapProfileArgs",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("policy", named("SandboxPolicy")),
                Parameter::required("options", named("WritableRootOptions")),
                default_parameter("variant", named("BwrapVariant"), DefaultArgument::Text("full")),
                default_parameter(
                    "aliased",
                    TsType::Array(Box::new(named("string")), true),
                    DefaultArgument::EmptyArray,
                ),
            ],
            result: applied("Promise", vec![TsType::Array(Box::new(named("string")), true)]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "bwrapProfile",
            packet: Packet::Array(vec![
                Argument::Binding("policy"),
                Argument::Binding("options"),
                Argument::Binding("variant"),
                Argument::Binding("aliased"),
            ]),
            hooks: Hooks::Named("effects"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "bwrapProbeArgs",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("workspaceRoot", named("string")),
                Parameter::required("variant", named("BwrapVariant")),
            ],
            result: TsType::Array(Box::new(named("string")), true),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "bwrapProbe",
            packet: Packet::Array(vec![Argument::Binding("workspaceRoot"), Argument::Binding("variant")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "bwrapNetworkEnforcement",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("network", named("NetworkMode"))],
            result: named("NetworkEnforcement"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "networkEnforcement",
            packet: Packet::Array(vec![Argument::Binding("network")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

pub(super) fn sandbox_node_backends_seatbelt(module: &mut Module) {
    link(module, false, &[Value("grantLayers")], "@alvin0/ai-agent-sdk-sandbox");
    link(
        module,
        false,
        &[
            Type("NetworkEnforcement"),
            Type("NetworkMode"),
            Type("RunnerFailureRule"),
            Type("SandboxPolicy"),
            Type("WritableRootOptions"),
        ],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(module, false, &[Value("spawnSync")], "node:child_process");
    link(module, false, &[Value("sandboxGlue")], "../internal/bridge.ts");
    link(module, false, &[Value("nodePathResolver")], "../fs/resolver.ts");
    module.module_docs(&["Program name; ships with macOS."]);
    runtime_constant(
        module,
        "SEATBELT_PROGRAM",
        Some(literal("/usr/bin/sandbox-exec")),
        Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltProgram",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    runtime_constant(
        module,
        "SEATBELT_DENIAL_SIGNATURES",
        Some(TsType::Array(Box::new(named("string")), true)),
        Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltDenialSignatures",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    runtime_constant(
        module,
        "SEATBELT_RUNNER_FAILURE_RULES",
        Some(TsType::Array(Box::new(named("RunnerFailureRule")), true)),
        Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltFailureRules",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    runtime_constant(
        module,
        "SEATBELT_VALIDATED_FAILURE_RULES",
        Some(TsType::Array(Box::new(named("RunnerFailureRule")), true)),
        Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltValidatedRules",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
    );
    hooks(
        module,
        "effects",
        &vec![
            Capability::Binding("grantLayers"),
            Capability::Binding("spawnSync"),
            Capability::SpreadCall("nodePathResolver"),
        ],
    );
    Forward {
        name: "seatbeltProfileArgs",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("policy", named("SandboxPolicy")),
                Parameter::required("options", named("WritableRootOptions")),
                default_parameter(
                    "aliased",
                    TsType::Array(Box::new(named("string")), true),
                    DefaultArgument::EmptyArray,
                ),
            ],
            result: applied("Promise", vec![TsType::Array(Box::new(named("string")), true)]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltProfile",
            packet: Packet::Array(vec![
                Argument::Binding("policy"),
                Argument::Binding("options"),
                Argument::Binding("aliased"),
            ]),
            hooks: Hooks::Named("effects"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "seatbeltProfileAccepted",
        comments: &["Apply one generated profile to `true` and remember whether it was accepted."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("profile", named("string"))],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltAccepted",
            packet: Packet::Array(vec![Argument::Binding("profile")]),
            hooks: Hooks::Named("effects"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "seatbeltNetworkEnforcement",
        comments: &["What this backend achieves for a network mode."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("network", named("NetworkMode"))],
            result: named("NetworkEnforcement"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "networkEnforcement",
            packet: Packet::Array(vec![Argument::Binding("network")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "seatbeltProbeArgs",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![],
            result: TsType::Array(Box::new(named("string")), true),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "seatbeltProbe",
            packet: Packet::Flat(vec![]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
