use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

struct AliasScan;
impl Declaration for AliasScan {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "AliasScan",
            docs: &["What a scan found, and whether it finished."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "aliased",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    false,
                    &["Files inside the granted roots whose inode carries another name."],
                ),
                field(
                    "complete",
                    named("boolean"),
                    true,
                    false,
                    &[
                        "Whether every file under the roots was examined. A scan that stopped at its",
                        "bound cannot prove the absence of an alias, so enforcement is reported as",
                        "partial rather than claimed complete.",
                    ],
                ),
                field(
                    "examined",
                    named("number"),
                    true,
                    false,
                    &["How many entries were examined, so a caller can see what a scan costs."],
                ),
            ],
        }
    }
}

struct AliasScanOptions;
impl Declaration for AliasScanOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "AliasScanOptions",
            docs: &["How far a scan may go before it gives up rather than stall a spawn."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "maxEntries",
                    named("number"),
                    true,
                    true,
                    &["Maximum entries to examine across all roots."],
                ),
                field(
                    "maxDepth",
                    named("number"),
                    true,
                    true,
                    &["Maximum directory depth below each root."],
                ),
            ],
        }
    }
}

pub(super) fn sandbox_node_aliases(module: &mut Module) {
    module.module_docs(&[
        "Finding the inodes a path boundary cannot see.",
        "",
        "A hard link gives one inode two names. The kernel profiles bind paths, so a",
        "name inside the workspace and a name outside it are two grants over one file:",
        "writing through the inside name reaches the outside one, and no mount in the",
        "profile disagrees. Measured on both backends, that write landed.",
        "",
        "The fence refuses such a file because it can ask how many names the inode",
        "has. The profile can be given the same answer — but only if someone looks",
        "first, which is what this does: walk the granted roots, and report every file",
        "whose inode is reachable under a name this policy never examined.",
    ]);
    link(
        module,
        false,
        &[Value("readdir"), Value("lstat"), Value("realpath")],
        "node:fs/promises",
    );
    link(module, false, &[Value("join")], "node:path");
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    module.item::<AliasScan>();
    module.item::<AliasScanOptions>();
    Forward {
        name: "findAliasedPaths",
        comments: &[
            "Walk the granted roots for files with more than one name.",
            "",
            "Symlinked directories are not followed: what they point at is judged by the",
            "layer that named it, and following them would walk the whole filesystem from",
            "inside a workspace.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("roots", TsType::Array(Box::new(named("string")), true)),
                Parameter::defaulted("options", named("AliasScanOptions"), DefaultValue::EmptyObject),
            ],
            result: applied("Promise", vec![named("AliasScan")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "scanAliases",
            packet: Packet::Array(vec![Argument::Binding("roots"), Argument::Binding("options")]),
            hooks: Hooks::Inline(vec![
                Capability::Binding("readdir"),
                Capability::Binding("lstat"),
                Capability::Alias("canonical", "realpath"),
                Capability::Binding("join"),
            ]),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

pub(super) fn sandbox_node_local(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("createFsFence"),
            Value("SandboxUnavailableError"),
            Value("writableRoots"),
            Type("SandboxProvider"),
        ],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(
        module,
        false,
        &[Value("bwrapProfileArgs"), Value("BWRAP_DENIAL_SIGNATURES")],
        "./backends/bwrap.ts",
    );
    link(
        module,
        false,
        &[
            Value("seatbeltProfileAccepted"),
            Value("seatbeltProfileArgs"),
            Value("SEATBELT_VALIDATED_FAILURE_RULES"),
        ],
        "./backends/seatbelt.ts",
    );
    link(
        module,
        false,
        &[Value("WINDOWS_UNAVAILABLE_REASON")],
        "./backends/windows.ts",
    );
    link(module, false, &[Value("findAliasedPaths")], "./aliases.ts");
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    link(module, false, &[Value("sandboxEnv")], "./env.ts");
    link(
        module,
        false,
        &[Value("hardenedDeniedPaths"), Value("nodePathResolver")],
        "./fs/resolver.ts",
    );
    link(
        module,
        false,
        &[Value("platformChain"), Value("probeRunner"), Value("runnerDescriptor")],
        "./select.ts",
    );
    link(module, false, &[Type("LocalSandboxOptions")], "./local-options.ts");
    hooks(
        module,
        "effects",
        &vec![
            Capability::Member("platform", "process", "platform"),
            Capability::Binding("createFsFence"),
            Capability::Binding("SandboxUnavailableError"),
            Capability::Binding("writableRoots"),
            Capability::Binding("bwrapProfileArgs"),
            Capability::Binding("BWRAP_DENIAL_SIGNATURES"),
            Capability::Binding("seatbeltProfileAccepted"),
            Capability::Binding("seatbeltProfileArgs"),
            Capability::Binding("SEATBELT_VALIDATED_FAILURE_RULES"),
            Capability::Binding("WINDOWS_UNAVAILABLE_REASON"),
            Capability::Binding("findAliasedPaths"),
            Capability::Binding("sandboxEnv"),
            Capability::Binding("hardenedDeniedPaths"),
            Capability::Binding("nodePathResolver"),
            Capability::Binding("platformChain"),
            Capability::Binding("probeRunner"),
            Capability::Binding("runnerDescriptor"),
        ],
    );
    Forward {
        name: "localSandbox",
        comments: &["Build a local provider with runner selection cached for its lifetime."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("LocalSandboxOptions"),
                DefaultValue::EmptyObject,
            )],
            result: named("SandboxProvider"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation: "localSandbox",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Named("effects"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
