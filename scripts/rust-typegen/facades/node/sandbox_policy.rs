use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

struct SandboxDependencyReport;
impl Declaration for SandboxDependencyReport {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SandboxDependencyReport",
            docs: &["What the host can and cannot do, and what to install to change that."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("platform", named("string"), true, false, &[]),
                field(
                    "backend",
                    named("RunnerId"),
                    true,
                    true,
                    &["The rung that would be selected, when one is usable."],
                ),
                field(
                    "enforcement",
                    named("SandboxEnforcement"),
                    true,
                    true,
                    &["How completely that rung enforces; absent when none is usable."],
                ),
                field(
                    "errors",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    false,
                    &["Conditions that prevent process confinement entirely."],
                ),
                field(
                    "warnings",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    false,
                    &["Conditions that narrow enforcement without disabling it."],
                ),
                field(
                    "fenceAvailable",
                    TsType::Literal("true".into()),
                    true,
                    false,
                    &["Whether the in-process fence is available; it always is."],
                ),
            ],
        }
    }
}

pub(super) fn doctor(module: &mut Module) {
    module.module_docs(&[
        "Dependency diagnosis.",
        "",
        "A sandbox that silently turns itself off because a tool is missing is worse",
        "than no sandbox: the operator configured a boundary, sees no error, and",
        "believes it is enforced. This reports why confinement is unavailable in terms",
        "an operator can act on, so a caller can surface it at startup.",
    ]);
    link(
        module,
        false,
        &[Type("SandboxEnforcement")],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(module, false, &[Value("probeRunner"), Type("RunnerId")], "./select.ts");
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    module.item::<SandboxDependencyReport>();
    Forward {
        name: "checkSandboxDependencies",
        comments: &[
            "Operator-facing remediation per rung.",
            "\n",
            "Diagnose process-confinement availability on this host.",
            "@param workspaceRoot - an absolute directory the probe can chdir into.",
            "@param platform - platform identifier; defaults to the running one.",
            "@param probeTimeoutMs - per-candidate probe timeout.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("workspaceRoot", named("string")),
                default_parameter(
                    "platform",
                    named("string"),
                    DefaultArgument::Member("process", "platform"),
                ),
                Parameter::optional("probeTimeoutMs", named("number")),
            ],
            result: named("SandboxDependencyReport"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "checkSandboxDependencies",
            packet: Packet::Array(vec![
                Argument::Binding("workspaceRoot"),
                Argument::Binding("platform"),
                Argument::Binding("probeTimeoutMs"),
            ]),
            hooks: Hooks::Inline(vec![Capability::Binding("probeRunner")]),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "sandboxUnavailableReason",
        comments: &[
            "A single sentence explaining why an explicitly requested sandbox cannot run,",
            "or `undefined` when it can. Intended to be surfaced once at startup.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("report", named("SandboxDependencyReport"))],
            result: TsType::Union(vec![named("string"), named("undefined")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "sandboxUnavailableReason",
            packet: Packet::Array(vec![Argument::Binding("report")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

struct ConfinedEnvOptions;
impl Declaration for ConfinedEnvOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ConfinedEnvOptions",
            docs: &["How the environment for a confined execution is assembled."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "env",
                    applied(
                        "Readonly",
                        vec![applied(
                            "Record",
                            vec![
                                named("string"),
                                TsType::Union(vec![named("string"), named("undefined")]),
                            ],
                        )],
                    ),
                    true,
                    true,
                    &["Source environment; defaults to the current process's."],
                ),
                field(
                    "allow",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    true,
                    &["Extra names to pass through, beyond {@link BASELINE_ENV_NAMES}."],
                ),
                field(
                    "inherit",
                    named("boolean"),
                    true,
                    true,
                    &[
                        "Pass the whole source environment instead of the allow-list. The",
                        "credential-shaped names are still removed — an operator asking for the",
                        "caller's environment is asking for its configuration, not its secrets.",
                    ],
                ),
            ],
        }
    }
}

pub(super) fn env(module: &mut Module) {
    link(
        module,
        false,
        &[Value("policy"), Value("sandboxGlue")],
        "./internal/bridge.ts",
    );
    module.module_docs(&[
        "Environment markers, and the environment a confined execution should get.",
        "",
        "A file boundary says nothing about environment variables, and the process",
        "that spawns a confined command usually holds the credentials the agent runs",
        "on — `GITHUB_TOKEN`, `AWS_SECRET_ACCESS_KEY`, an API key. Inheriting the",
        "parent environment wholesale hands every one of them to the command, so the",
        "confinement stops at the filesystem while the secrets walk through.",
        "",
        "The default is therefore an allow-list: enough for a program to run, and",
        "nothing that identifies the caller.",
        "\n",
        "Set to the selected backend id whenever confinement is active.",
    ]);
    crate::facades::export_string(module, "SANDBOX_ENV_VAR", super::sandbox_defaults::ENV_MARKER);
    module.module_docs(&["Set to the active file-effect mode whenever confinement is active."]);
    crate::facades::export_string(module, "SANDBOX_MODE_ENV_VAR", super::sandbox_defaults::MODE_ENV_MARKER);
    Forward {
        name: "sandboxEnv",
        comments: &["The environment additions one confined execution should carry."],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("backend", named("string")),
                Parameter::required("mode", named("string")),
            ],
            result: applied(
                "Readonly",
                vec![applied("Record", vec![named("string"), named("string")])],
            ),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "sandboxEnv",
            packet: Packet::Array(vec![Argument::Binding("backend"), Argument::Binding("mode")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "insideSandbox",
        comments: &["Whether the current process is itself running inside a sandbox."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required(
                "env",
                applied(
                    "Readonly",
                    vec![applied(
                        "Record",
                        vec![
                            named("string"),
                            TsType::Union(vec![named("string"), named("undefined")]),
                        ],
                    )],
                ),
            )],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "insideSandbox",
            packet: Packet::Array(vec![Argument::Binding("env")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    module.module_docs(&[
        "Variables a confined command receives by default: locale, paths, and the",
        "handful of names a shell or toolchain needs to start at all. Nothing here",
        "identifies the caller or authorizes anything on their behalf.",
    ]);
    baseline(module);
    Forward {
        name: "isSecretEnvName",
        comments: &[
            "Names that carry a credential regardless of which tool defined them. Applied",
            "even to explicitly allowed variables, because an allow-list is written once",
            "and the environment keeps changing.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("name", named("string"))],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "node.secret",
            packet: Packet::Flat(vec![Argument::Binding("name")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    module.item::<ConfinedEnvOptions>();
    Forward {
        name: "confinedEnv",
        comments: &[
            "Build the environment a confined execution receives.",
            "@param additions - the confinement markers from `confine()`.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::defaulted(
                    "additions",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])],
                    ),
                    DefaultValue::EmptyObject,
                ),
                Parameter::defaulted("options", named("ConfinedEnvOptions"), DefaultValue::EmptyObject),
            ],
            result: applied(
                "Readonly",
                vec![applied("Record", vec![named("string"), named("string")])],
            ),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "confinedEnv",
            packet: Packet::Array(vec![Argument::Binding("additions"), Argument::Binding("options")]),
            hooks: Hooks::Inline(vec![Capability::Binding("process")]),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

fn baseline(module: &mut Module) {
    use crate::facades::constants_shape::{Value, emit};
    emit(
        module,
        true,
        "BASELINE_ENV_NAMES",
        Some(TsType::Array(Box::new(named("string")), true)),
        Value::Array(
            super::sandbox_defaults::BASELINE
                .iter()
                .map(|name| Value::Text(name))
                .collect(),
        )
        .freeze(),
    );
}
