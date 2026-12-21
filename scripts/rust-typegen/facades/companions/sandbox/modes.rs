use super::super::forward::{ResultView, constant};
use super::super::options::{CapturedScalar, NullableSelection};
use crate::facades::{Binding::Value, Module, applied, link, named};
use crate::render::{Declaration, Item, Type, literal};

macro_rules! declared_union {
    ($name:ident, [$($doc:literal),+ $(,)?], [$($value:literal),+ $(,)?]) => {
        struct $name;
        impl Declaration for $name {
            fn declaration() -> Item {
                Item::Alias {
                    exported: true, name: stringify!($name), docs: &[$($doc),+], generic: vec![],
                    ty: Type::Union(vec![$(literal($value)),+]),
                }
            }
        }
    };
}

declared_union!(
    SandboxMode,
    [
        "File-effect policy for confined processes. `read-only` permits only the sinks",
        "a shell requires (`/dev/null` and its platform equivalent); `workspace-write`",
        "additionally permits the workspace root and a backend-defined temp area;",
        "`danger-full-access` bypasses confinement entirely.",
        "",
        "Network reachability and process visibility are deliberately outside this",
        "vocabulary — they are governed by their own seam, not by a file-effect mode.",
    ],
    ["read-only", "workspace-write", "danger-full-access"]
);

struct ConfinedSandboxMode;
impl Declaration for ConfinedSandboxMode {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "ConfinedSandboxMode",
            docs: &["A confining mode — the only modes a provider can be asked to enforce."],
            generic: vec![],
            ty: applied("Exclude", vec![named("SandboxMode"), literal("danger-full-access")]),
        }
    }
}

declared_union!(
    SandboxEnforcement,
    [
        "Enforcement completeness for this host, reported as a fact rather than",
        "promised. `partial` means the selected backend cannot govern every file",
        "effect the mode promises; `fence-only` means no process confinement exists on",
        "this platform and just the in-process path fence applies, so a consumer that",
        "needs a kernel boundary must reject it rather than treat it as enforcement.",
    ],
    ["full", "partial", "fence-only"]
);

declared_union!(
    NetworkMode,
    [
        "What a confined execution may reach.",
        "",
        "`loopback` is not a weaker `deny`: it is what a command needs when the",
        "deployment runs a proxy or a language server it is meant to talk to, and",
        "nothing else. On a host whose only mechanism is a network namespace the two",
        "enforce identically, which the enforcement report says rather than hides.",
    ],
    ["deny", "loopback", "allow-all"]
);

declared_union!(
    NetworkEnforcement,
    ["How completely a backend enforces a network mode."],
    ["full", "loopback-only", "none",]
);

fn scalar(
    name: &'static str,
    param: &'static str,
    input: &'static str,
    result: &'static str,
    predicate: bool,
    comments: crate::render::Docs,
) -> CapturedScalar {
    CapturedScalar {
        entry: "call",
        capture: "modeFact",
        name,
        param,
        input,
        result,
        predicate,
        comments,
    }
}

pub(in crate::facades::companions) fn mode(module: &mut Module) {
    link(
        module,
        false,
        &[Value("call"), Value("modeFact")],
        "./internal/call.ts",
    );
    module.item::<SandboxMode>();
    module.item::<ConfinedSandboxMode>();
    module.item::<SandboxEnforcement>();
    constant(
        module,
        "call",
        "SANDBOX_MODES",
        "modes",
        &["Every mode, in widening order of authority."],
        super::array(named("SandboxMode"), true),
        ResultView::Frozen,
    );
    module.line("/** Whether an arbitrary value is one of the known sandbox modes. */");
    module.line("export function isSandboxMode(value: unknown): value is SandboxMode {");
    module.line("  return typeof value === 'string' && (SANDBOX_MODES as readonly string[]).includes(value)");
    module.line("}");
    module.line("");
    scalar(
        "isConfinedMode",
        "mode",
        "SandboxMode",
        "ConfinedSandboxMode",
        true,
        &["Whether a mode still asks a provider to confine the execution."],
    )
    .emit(module);
    module.line("/** Rank used when a narrower mode must not be widened by a weaker source. */");
    module.line("export function modeAuthority(mode: SandboxMode): number {");
    module.line("  return SANDBOX_MODES.indexOf(mode)");
    module.line("}");
}

pub(in crate::facades::companions) fn network(module: &mut Module) {
    link(
        module,
        false,
        &[Value("call"), Value("modeFact"), Value("modeInput")],
        "./internal/call.ts",
    );
    module.item::<NetworkMode>();
    constant(
        module,
        "call",
        "NETWORK_MODES",
        "networkModes",
        &["Every network mode, in widening order of reach."],
        super::array(named("NetworkMode"), true),
        ResultView::Frozen,
    );
    module.item::<NetworkEnforcement>();
    scalar(
        "isNetworkMode",
        "value",
        "unknown",
        "NetworkMode",
        true,
        &["Whether an arbitrary value is one of the known network modes."],
    )
    .emit(module);
    scalar(
        "networkAuthority",
        "mode",
        "NetworkMode",
        "number",
        false,
        &["Rank used so an untrusted request can narrow reach but never widen it."],
    )
    .emit(module);
    NullableSelection {
        name: "narrowNetwork",
        entry: "call",
        operation: "narrowNetworkRequested",
        first: ("ceiling", "modeFact"),
        optional: ("requested", "modeInput"),
        result: "NetworkMode",
        comments: &[
            "Narrow a network mode toward a stricter one, refusing to widen.",
            "@param ceiling - the reach already permitted.",
            "@param requested - the reach being asked for.",
            "@returns the stricter of the two.",
        ],
    }
    .emit(module);
}
