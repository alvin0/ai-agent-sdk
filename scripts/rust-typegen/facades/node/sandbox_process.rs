use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

const SANDBOX: &str = "@alvin0/ai-agent-sdk-sandbox";

/// One `sandboxGlue` forward that passes every parameter, in order.
fn forward(
    module: &mut Module,
    name: &'static str,
    comments: crate::facades::Docs,
    signature: Signature,
    operation: &'static str,
    hooks: Hooks,
) {
    let packet = signature
        .params
        .iter()
        .map(|param| Argument::Binding(param.name))
        .collect();
    Forward {
        name,
        comments,
        signature,
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "sandboxGlue",
            operation,
            packet: Packet::Array(packet),
            hooks,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

fn readonly_numbers() -> TsType {
    TsType::Array(Box::new(named("number")), true)
}

fn host_platform() -> Parameter {
    default_parameter(
        "platform",
        named("string"),
        DefaultArgument::Member("process", "platform"),
    )
}

pub(super) fn resolver(module: &mut Module) {
    module.module_docs(&["Node filesystem facts for the Universal contract's injected resolver."]);
    link(
        module,
        false,
        &[Value("lstat"), Value("readlink"), Value("realpath"), Value("stat")],
        "node:fs/promises",
    );
    link(module, false, &[Value("homedir"), Value("tmpdir")], "node:os");
    link(
        module,
        false,
        &[Value("basename"), Value("dirname"), Value("join")],
        "node:path",
    );
    link(module, false, &[Type("PathResolver")], SANDBOX);
    link(module, false, &[Value("normalizePath")], SANDBOX);
    link(module, false, &[Value("sandboxGlue")], "../internal/bridge.ts");
    hooks(
        module,
        "facts",
        &[
            Capability::Binding("realpath"),
            Capability::Binding("lstat"),
            Capability::Binding("readlink"),
            Capability::Binding("stat"),
            Capability::Binding("homedir"),
            Capability::Binding("tmpdir"),
            Capability::Binding("basename"),
            Capability::Binding("dirname"),
            Capability::Binding("join"),
            Capability::Binding("normalizePath"),
            Capability::Binding("process"),
        ],
    );
    forward(
        module,
        "nodePathResolver",
        &["A resolver backed by the real filesystem."],
        Signature::new(vec![], named("PathResolver")),
        "nodePathResolver",
        Hooks::Named("facts"),
    );
    forward(
        module,
        "defaultTempRoots",
        &[
            "Temp roots `workspace-write` grants in addition to the workspace.",
            "",
            "Reported as the host temp directory so the in-process fence and the kernel",
            "profiles agree on the same answer. The bwrap backend substitutes an ephemeral",
            "`/tmp` for it, which is narrower, never wider.",
        ],
        Signature::new(vec![], TsType::Array(Box::new(named("string")), true)),
        "nodeTempRoots",
        Hooks::Named("facts"),
    );
    forward(
        module,
        "isDirectory",
        &["Whether a path exists and is a directory; drives mask selection."],
        Signature::new(
            vec![Parameter::required("path", named("string"))],
            applied("Promise", vec![named("boolean")]),
        ),
        "nodeIsDirectory",
        Hooks::Named("facts"),
    );
    forward(
        module,
        "hardenedDeniedPaths",
        &[
            "Paths hidden from every confined execution by default.",
            "",
            "Two classes, both demonstrated to matter. Credential stores because reading",
            "is otherwise unconfined — the host filesystem is bound read-only, so a",
            "private key is as readable inside the sandbox as outside it. Host daemon",
            "sockets because connecting to one is not a file write and therefore passes",
            "straight through a write boundary: a reachable container socket is host root,",
            "and an agent socket signs on the user's behalf.",
        ],
        Signature::new(
            vec![default_parameter(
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
                DefaultArgument::Member("process", "env"),
            )],
            TsType::Array(Box::new(named("string")), true),
        ),
        "nodeHardenedPaths",
        Hooks::Named("facts"),
    );
}

struct TerminateOptions;
impl Declaration for TerminateOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "TerminateOptions",
            docs: &["How a confined execution is torn down."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "graceMs",
                    named("number"),
                    true,
                    true,
                    &["Time allowed for a graceful exit before the group is killed."],
                ),
                field(
                    "sweep",
                    named("boolean"),
                    true,
                    true,
                    &[
                        "Also hunt descendants that left the process group. Defaults to on wherever",
                        "the backend has no PID namespace to do it for us.",
                    ],
                ),
                field(
                    "platform",
                    named("string"),
                    true,
                    true,
                    &["Platform identifier; defaults to the running one. Injectable for tests."],
                ),
            ],
        }
    }
}

struct TerminateResult;
impl Declaration for TerminateResult {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "TerminateResult",
            docs: &["What the teardown actually reached."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "signalled",
                    readonly_numbers(),
                    true,
                    false,
                    &["Process ids signalled, including the sandbox process itself."],
                ),
                field(
                    "strays",
                    named("boolean"),
                    true,
                    false,
                    &["Whether a descendant was found outside the process group."],
                ),
            ],
        }
    }
}

fn process_hooks(module: &mut Module, extra: &[&'static str]) {
    let fields = ["process", "spawnSync"]
        .iter()
        .chain(extra)
        .map(|name| Capability::Binding(name))
        .collect::<Vec<_>>();
    hooks(module, "host", &fields);
}

pub(super) fn terminate(module: &mut Module) {
    module.module_docs(&[
        "Tearing down a confined execution and everything it started.",
        "",
        "Killing the process a runner spawned is not the same as ending the work.",
        "Measured on macOS, a command that forks twice and calls `setsid` kept writing",
        "after its sandbox was killed: it had left the process group and been",
        "reparented, so nothing connected it to the execution any more. On Linux the",
        "PID namespace makes this a non-issue — bubblewrap's `--die-with-parent` takes",
        "the whole namespace down — which is exactly why the platforms need different",
        "handling rather than the same hopeful `child.kill()`.",
    ]);
    link(
        module,
        false,
        &[Value("spawnSync"), Type("ChildProcess")],
        "node:child_process",
    );
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    module.item::<TerminateOptions>();
    module.item::<TerminateResult>();
    process_hooks(module, &[]);
    forward(
        module,
        "terminateConfined",
        &[
            "End a confined execution and its descendants.",
            "@param child - the process returned by spawning `confine()`'s argv.",
        ],
        Signature::new(
            vec![
                Parameter::required("child", named("ChildProcess")),
                Parameter::defaulted("options", named("TerminateOptions"), DefaultValue::EmptyObject),
            ],
            applied("Promise", vec![named("TerminateResult")]),
        ),
        "nodeTerminate",
        Hooks::Named("host"),
    );
    forward(
        module,
        "descendantsOf",
        &[
            "Every process reachable from `root` through parent links, plus everything",
            "sharing its process group.",
            "",
            "A process that forks twice is reparented away from its own tree and changes",
            "group when it calls `setsid`, so it appears in neither — closing that needs",
            "fork notifications from the kernel, which Node does not expose. This finds",
            "the rest.",
        ],
        Signature::new(
            vec![Parameter::required("root", named("number")), host_platform()],
            readonly_numbers(),
        ),
        "nodeDescendants",
        Hooks::Named("host"),
    );
}

pub(super) fn supervise(module: &mut Module) {
    module.module_docs(&[
        "Watching what a confined execution consumes, and ending it when it stops",
        "being reasonable.",
        "",
        "This is not a quota. A quota is the kernel refusing the allocation; this is",
        "a sampler that notices afterwards and tears the execution down. The",
        "difference is a spike between two samples, which a host with cgroup v2 or a",
        "Job Object would have refused outright — so the enforcement level reported",
        "here is `monitor`, and a caller that needs `quota` is told it cannot have it",
        "rather than left to assume.",
        "",
        "It is still the difference between a fork storm that ends in a second and one",
        "that takes the host down.",
    ]);
    link(
        module,
        false,
        &[Value("spawnSync"), Type("ChildProcess")],
        "node:child_process",
    );
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    link(
        module,
        false,
        &[
            Value("breachedLimit"),
            Value("hasResourceLimits"),
            Type("ResourceBreach"),
            Type("ResourceEnforcement"),
            Type("ResourceLimits"),
            Type("ResourceUsage"),
        ],
        SANDBOX,
    );
    crate::companions::sandbox_node::supervise::emit_0(module);
    process_hooks(module, &["breachedLimit", "hasResourceLimits"]);
    forward(
        module,
        "resourceEnforcement",
        &[
            "What this host can promise for resource limits.",
            "",
            "Always `monitor` where an execution can be supervised at all, because no",
            "kernel quota is applied here: saying `quota` would claim the allocation is",
            "refused, and it is not.",
        ],
        Signature::new(
            vec![Parameter::required("limits", named("ResourceLimits"))],
            named("ResourceEnforcement"),
        ),
        "nodeResourceEnforcement",
        Hooks::Named("host"),
    );
    forward(
        module,
        "superviseConfined",
        &[
            "Watch a confined execution against its limits.",
            "@param child - the process returned by spawning `confine()`'s argv.",
        ],
        Signature::new(
            vec![
                Parameter::required("child", named("ChildProcess")),
                Parameter::defaulted("options", named("SuperviseOptions"), DefaultValue::EmptyObject),
            ],
            named("Supervision"),
        ),
        "nodeSupervise",
        Hooks::Named("host"),
    );
    crate::companions::sandbox_node::supervise::emit_1(module);
    forward(
        module,
        "sampleTree",
        &[
            "Read resident memory, process count and CPU time for a process tree.",
            "",
            "Reads the process table rather than any per-process API, because the tree is",
            "what consumes the host and a single pid says nothing about what it spawned.",
        ],
        Signature::new(
            vec![Parameter::required("root", named("number")), host_platform()],
            named("TreeSample"),
        ),
        "nodeSampleTree",
        Hooks::Named("host"),
    );
    forward(
        module,
        "parseCpuTime",
        &["Parse the `ps` TIME column, which is `[[dd-]hh:]mm:ss[.ff]`."],
        Signature::new(vec![Parameter::required("value", named("string"))], named("number")),
        "nodeCpuTime",
        Hooks::Named("host"),
    );
}
