use super::super::constants_shape::{Value as Constant, emit as emit_constant};
use super::super::{
    Binding::{Type, Value},
    Body, Function, Hook, Module, Parameter, Signature, applied, emit_hooks, export_string, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

#[path = "../../../../rust/core/src/sandbox/node/runner_facts.rs"]
mod facts;

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("spawnSync")], "node:child_process");
    link(
        module,
        false,
        &[Type("RunnerFailureRule"), Type("SandboxEnforcement")],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(
        module,
        false,
        &[Value("policy"), Value("sandboxGlue")],
        "./internal/bridge.ts",
    );
    link(
        module,
        false,
        &[
            Value("BWRAP_DENIAL_SIGNATURES"),
            Value("BWRAP_PROGRAM"),
            Value("BWRAP_RUNNER_FAILURE_RULES"),
            Value("bwrapProbeArgs"),
        ],
        "./backends/bwrap.ts",
    );
    link(
        module,
        false,
        &[
            Value("SEATBELT_DENIAL_SIGNATURES"),
            Value("SEATBELT_PROGRAM"),
            Value("SEATBELT_RUNNER_FAILURE_RULES"),
            Value("seatbeltProbeArgs"),
        ],
        "./backends/seatbelt.ts",
    );
    module.item::<Id>();
    module.item::<Descriptor>();
    chains(module);
    descriptors(module);
    let [major, minor, patch] = facts::MINIMUM_SAFE_VERSION;
    module.module_docs(&["First upstream release containing the bubblewrap setup fix."]);
    export_string(
        module,
        "MINIMUM_SAFE_BWRAP_VERSION",
        &format!("{major}.{minor}.{patch}"),
    );
    let param = |name, ty| Parameter::required(name, named(ty));
    for function in [
        Function {
            name: "isSafeBubblewrapVersion",
            comments: &["Whether the version identifies a bubblewrap release with the setup fix."],
            overloads: vec![],
            signature: Signature::new(vec![param("output", "string")], named("boolean")),
            body: Body::DirectOperation {
                entry: "policy",
                operation: "node.bwrapVersion",
            },
        },
        Function {
            name: "runnerDescriptor",
            comments: &["The static facts for one rung."],
            overloads: vec![],
            signature: Signature::new(vec![param("id", "RunnerId")], named("RunnerDescriptor")),
            body: Body::Lookup {
                table: "DESCRIPTORS",
                fresh_empty: false,
            },
        },
        Function {
            name: "platformChain",
            comments: &["The candidate chain for a platform."],
            overloads: vec![],
            signature: Signature::new(vec![param("platform", "string")], array("RunnerId")),
            body: Body::Lookup {
                table: "PLATFORM_CHAINS",
                fresh_empty: true,
            },
        },
        Function {
            name: "probeRunner",
            comments: &["Functionally probe one rung by applying its read-only profile."],
            overloads: vec![],
            signature: Signature::new(
                vec![
                    param("id", "RunnerId"),
                    param("workspaceRoot", "string"),
                    param("timeoutMs", "number"),
                ],
                named("boolean"),
            ),
            body: Body::Glue {
                entry: "sandboxGlue",
                operation: "probeRunner",
                hooks: "hooks",
            },
        },
    ] {
        function.emit(module);
    }
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Alias("descriptors", "DESCRIPTORS"),
            Hook::Value("spawnSync"),
            Hook::Value("bwrapProbeArgs"),
            Hook::Value("seatbeltProbeArgs"),
        ],
    );
}

struct Id;
impl Declaration for Id {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "RunnerId",
            docs: &["A process-confinement rung this package can select."],
            generic: vec![],
            ty: TsType::Union(facts::RUNNERS.iter().map(|runner| literal(runner.id)).collect()),
        }
    }
}

struct Descriptor;
impl Declaration for Descriptor {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "RunnerDescriptor",
            docs: &["Everything a runner contributes to a wrap."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("id", named("RunnerId"), true, false, &[]),
                field(
                    "program",
                    named("string"),
                    true,
                    false,
                    &["Program to spawn, resolved on PATH or by absolute path."],
                ),
                field("enforcement", named("SandboxEnforcement"), true, false, &[]),
                field("separator", array("string"), true, false, &[]),
                field("denialSignatures", array("string"), true, false, &[]),
                field("runnerFailureRules", array("RunnerFailureRule"), true, false, &[]),
            ],
        }
    }
}

fn array(ty: &'static str) -> TsType {
    TsType::Array(Box::new(named(ty)), true)
}

fn chains(module: &mut Module) {
    let ty = applied(
        "Readonly",
        vec![applied("Record", vec![named("string"), array("RunnerId")])],
    );
    let entries = facts::CHAINS
        .iter()
        .map(|&(platform, chain)| {
            let values = chain.iter().map(|&id| Constant::Text(id)).collect();
            (platform, Constant::Array(values).narrow().freeze())
        })
        .collect();
    module.module_docs(&["Candidate rungs per platform, in preference order."]);
    emit_constant(
        module,
        true,
        "PLATFORM_CHAINS",
        Some(ty),
        Constant::Record(entries).freeze(),
    );
}

fn descriptors(module: &mut Module) {
    let ty = applied(
        "Readonly",
        vec![applied("Record", vec![named("RunnerId"), named("RunnerDescriptor")])],
    );
    let entries = facts::RUNNERS
        .iter()
        .map(|runner| {
            let backend = if !runner.restricted && runner.separator.is_empty() {
                "SEATBELT"
            } else {
                "BWRAP"
            };
            let separator = runner
                .separator
                .iter()
                .map(|&separator| Constant::Text(separator))
                .collect();
            let fields = vec![
                ("id", Constant::Text(runner.id)),
                ("program", Constant::reference(format!("{backend}_PROGRAM"))),
                ("enforcement", Constant::Text(runner.enforcement).narrow()),
                ("separator", Constant::Array(separator).freeze()),
                (
                    "denialSignatures",
                    Constant::reference(format!("{backend}_DENIAL_SIGNATURES")),
                ),
                (
                    "runnerFailureRules",
                    Constant::reference(format!("{backend}_RUNNER_FAILURE_RULES")),
                ),
            ];
            (runner.id, Constant::Record(fields).freeze())
        })
        .collect();
    emit_constant(
        module,
        false,
        "DESCRIPTORS",
        Some(ty),
        Constant::Record(entries).freeze(),
    );
}
