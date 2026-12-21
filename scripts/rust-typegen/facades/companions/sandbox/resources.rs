use super::super::numeric_probe::NumericProbe;
use crate::facades::{Binding::Value, Module, field, link, named};
use crate::render::{Declaration, Item, Type, literal};

struct ResourceLimits;
impl Declaration for ResourceLimits {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ResourceLimits",
            docs: &["What a confined execution may consume. Every field is optional."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "wallClockMs",
                    named("number"),
                    true,
                    true,
                    &["Wall-clock time before the execution is ended."],
                ),
                field(
                    "memoryBytes",
                    named("number"),
                    true,
                    true,
                    &["Resident memory across the whole process tree."],
                ),
                field(
                    "processes",
                    named("number"),
                    true,
                    true,
                    &["Processes in the tree, including the sandbox process itself."],
                ),
                field(
                    "cpuMs",
                    named("number"),
                    true,
                    true,
                    &["Accumulated CPU time across the tree."],
                ),
            ],
        }
    }
}

struct ResourceUsage;
impl Declaration for ResourceUsage {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ResourceUsage",
            docs: &["What a supervised execution actually consumed."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "peakMemoryBytes",
                    named("number"),
                    true,
                    false,
                    &["Highest resident memory observed across the tree."],
                ),
                field(
                    "peakProcesses",
                    named("number"),
                    true,
                    false,
                    &["Highest process count observed in the tree."],
                ),
                field(
                    "cpuMs",
                    named("number"),
                    true,
                    false,
                    &["Highest accumulated CPU time observed."],
                ),
                field(
                    "wallClockMs",
                    named("number"),
                    true,
                    false,
                    &["Wall-clock time the execution ran for."],
                ),
            ],
        }
    }
}

struct ResourceEnforcement;
impl Declaration for ResourceEnforcement {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "ResourceEnforcement",
            docs: &[
                "How a host enforces those limits.",
                "",
                "`quota` means the kernel refuses to exceed them. `monitor` means they are",
                "sampled and the execution is ended once exceeded — which bounds a runaway but",
                "not the spike between two samples. `none` means nothing is watching.",
            ],
            generic: vec![],
            ty: Type::Union(vec![literal("quota"), literal("monitor"), literal("none")]),
        }
    }
}

struct ResourceBreach;
impl Declaration for ResourceBreach {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "ResourceBreach",
            docs: &["Why a supervised execution was ended."],
            generic: vec![],
            ty: Type::Union(vec![
                literal("wall-clock"),
                literal("memory"),
                literal("processes"),
                literal("cpu"),
            ]),
        }
    }
}

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(module, false, &[Value("call")], "./internal/call.ts");
    link(
        module,
        false,
        &[Value("requireSandboxRuntime")],
        "./internal/rust-runtime/index.ts",
    );
    module.item::<ResourceLimits>();
    module.item::<ResourceEnforcement>();
    module.item::<ResourceBreach>();
    module.item::<ResourceUsage>();
    super::super::forward::private_constant(
        module,
        "call",
        "breachOrder",
        "breachOrder",
        super::array(named("ResourceBreach"), true),
    );
    NumericProbe {
        accessor: "requireSandboxRuntime",
        binding: "sandboxResources",
        presence: "hasResourceLimits",
        first_excess: "breachedLimit",
        limit: "ResourceLimits",
        observation: "ResourceUsage",
        breach: "ResourceBreach",
        order: "breachOrder",
        presence_docs: &["Whether any limit is set at all, so a caller can skip supervision entirely."],
        excess_docs: &[
            "The first limit the usage exceeds, or `undefined` while it is within them.",
            "Checked in the order a runaway usually announces itself.",
        ],
        fields: &[
            ("wallClockMs", "wallClockMs"),
            ("processes", "peakProcesses"),
            ("memoryBytes", "peakMemoryBytes"),
            ("cpuMs", "cpuMs"),
        ],
    }
    .emit(module);
    super::super::runtime::attach(
        module,
        "hasResourceLimits",
        "@alvin0/ai-agent-sdk/sandbox-node-policy",
        "call",
    );
    super::super::runtime::attach_bridge(
        module,
        "hasResourceLimits",
        "@alvin0/ai-agent-sdk/sandbox-node-glue",
        "requireSandboxRuntime",
        "sandboxJsBridge",
    );
}
