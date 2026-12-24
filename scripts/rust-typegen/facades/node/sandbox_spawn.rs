use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

struct SandboxSpawnOptions;
impl Declaration for SandboxSpawnOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SandboxSpawnOptions",
            docs: &["The `stdio` and `env` a confined execution should be spawned with."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "stdio",
                    TsType::Array(Box::new(TsType::Union(vec![literal("ignore"), literal("pipe")])), true),
                    true,
                    false,
                    &[
                        "The standard streams, plus a pipe at the runner's status descriptor when it",
                        "has one. Nothing else: an inherited capability rides along otherwise.",
                    ],
                ),
                field(
                    "env",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])],
                    ),
                    true,
                    false,
                    &["The allowed environment plus the confinement markers."],
                ),
                field(
                    "detached",
                    named("boolean"),
                    true,
                    false,
                    &["Whether the child leads its own process group, so it can be torn down."],
                ),
            ],
        }
    }
}

struct SandboxSpawnInput;
impl Declaration for SandboxSpawnInput {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SandboxSpawnInput",
            docs: &["How a confined execution is spawned."],
            generic: vec![],
            bases: vec![named("ConfinedEnvOptions")],
            members: vec![
                field(
                    "stdin",
                    TsType::Union(vec![literal("ignore"), literal("pipe")]),
                    true,
                    true,
                    &["Whether the child gets a pipe on stdin or nothing at all."],
                ),
                field(
                    "detached",
                    named("boolean"),
                    true,
                    true,
                    &[
                        "Make the child a process-group leader so the whole group can be signalled",
                        "at once. Required by `terminateConfined`, and on by default because a",
                        "command that outlives its cancellation is a command still writing.",
                    ],
                ),
            ],
        }
    }
}

pub(super) fn spawn(module: &mut Module) {
    module.module_docs(&[
        "Spawn options a confined execution must be given.",
        "",
        "Neither bubblewrap nor Seatbelt closes inherited file descriptors, and a",
        "descriptor is a capability the kernel already granted: a confined child",
        "holding an fd opened before the wrap can read and write through it no matter",
        "what the mounts say, because the path was never consulted again. The boundary",
        "therefore depends on the caller passing nothing but the three standard",
        "streams — which is easy to get wrong silently, so it is offered here rather",
        "than left as advice.",
    ]);
    link(module, false, &[Type("ConfinedArgv")], "@alvin0/ai-agent-sdk-sandbox");
    link(module, false, &[Type("ConfinedEnvOptions")], "./env.ts");
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    module.item::<SandboxSpawnOptions>();
    module.item::<SandboxSpawnInput>();
    Forward {
        name: "sandboxSpawnOptions",
        comments: &[
            "Build the spawn options for one wrapped argv.",
            "",
            "The environment is an allow-list, not an inheritance: the spawning process",
            "usually holds the credentials the agent runs on, and a file boundary says",
            "nothing about environment variables.",
            "",
            "@param confined - the result of `confine()`.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("confined", named("ConfinedArgv")),
                Parameter::defaulted("input", named("SandboxSpawnInput"), DefaultValue::EmptyObject),
            ],
            result: named("SandboxSpawnOptions"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "sandboxSpawnOptions",
            packet: Packet::Array(vec![Argument::Binding("confined"), Argument::Binding("input")]),
            hooks: Hooks::Inline(vec![Capability::Binding("process")]),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "sandboxChildStarted",
        comments: &[
            "Read the runner's own status report back from a finished spawn.",
            "",
            "@param confined - the wrap that produced the execution.",
            "@param output - `spawnSync`'s `output` array, or the collected text of the",
            "  status pipe for an async spawn.",
            "@returns whether the runner reported that it executed the command. A runner",
            "  without a status channel reports `undefined`, and classification then falls",
            "  back to stderr — which a command can forge.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("confined", named("ConfinedArgv")),
                Parameter::required(
                    "output",
                    TsType::Union(vec![
                        TsType::Array(
                            Box::new(TsType::Union(vec![
                                named("string"),
                                named("Buffer"),
                                TsType::Literal("null".into()),
                            ])),
                            true,
                        ),
                        named("string"),
                    ]),
                ),
            ],
            result: TsType::Union(vec![named("boolean"), named("undefined")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "sandboxChildStarted",
            packet: Packet::Array(vec![Argument::Binding("confined"), Argument::Binding("output")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
