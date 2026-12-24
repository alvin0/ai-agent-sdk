use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, field, link, named,
};
use crate::render::{Declaration, Docs, Item, Type as TsType, docs, literal, quote};

const HOOKS: &str = "hooks";

macro_rules! declaration {
    ($module:expr, $kind:ident { $($fields:tt)* }) => {{
        struct Schema;
        impl Declaration for Schema {
            fn declaration() -> Item {
                Item::$kind { $($fields)* }
            }
        }
        $module.item::<Schema>();
    }};
}

/// `requireSandboxRuntime().sandboxJsBridge(operation, [args], hooks)`.
fn bridge(module: &mut Module, name: &str, comments: Docs, signature: Signature, operation: &str, cast: TsType) {
    emit_bridge(module, name, comments, signature, operation, cast, None);
}

/// A bridge call whose result narrows its first parameter.
fn emit_bridge(
    module: &mut Module,
    name: &str,
    comments: Docs,
    signature: Signature,
    operation: &str,
    cast: TsType,
    predicate: Option<&str>,
) {
    let comments = docs(comments, 0);
    if !comments.is_empty() {
        module.line(comments.trim_end());
    }
    let args = signature.arguments();
    let cast = cast.render(&mut module.counts, 0, 0);
    let signature = match (predicate, signature.params.first()) {
        (Some(narrowed), Some(subject)) => {
            format!("({}): {} is {narrowed}", signature.parameters(module), subject.name)
        }
        _ => signature.render(module),
    };
    module.line(&format!("export function {name}{signature} {{"));
    module.line(&format!(
        "  return requireSandboxRuntime().sandboxJsBridge({}, [{args}], {HOOKS}) as {cast}",
        quote(operation)
    ));
    module.line("}");
}

fn hooks(module: &mut Module, names: &[&str]) {
    module.line(&format!("const {HOOKS} = {{ {} }}", names.join(", ")));
}

fn runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireSandboxRuntime")],
        "./internal/rust-runtime/index.ts",
    );
}

fn entries() -> TsType {
    TsType::Array(Box::new(named("FileSystemEntry")), true)
}

pub(in crate::facades::companions) fn approval(module: &mut Module) {
    link(module, false, &[Type("FileSystemEntry")], "./entries.ts");
    link(
        module,
        false,
        &[Value("approvals"), Value("call")],
        "./internal/call.ts",
    );
    runtime(module);
    link(module, false, &[Type("SandboxMode")], "./mode.ts");
    link(module, false, &[Type("NetworkMode")], "./network.ts");
    declaration!(
        module,
        Alias {
            exported: true,
            name: "SandboxApprovalScope",
            docs: &["How long a minted approval remains usable."],
            generic: vec![],
            ty: TsType::Union(vec![literal("single-call"), literal("session")]),
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "SandboxApprovalGrant",
            docs: &["What an approval permits, beyond what the session already allows."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "scope",
                    named("SandboxApprovalScope"),
                    true,
                    true,
                    &[
                        "Whether the approval survives the call it was minted for.",
                        "",
                        "`single-call` — the default — is consumed the first time a policy is",
                        "resolved with it, so a grant given for one operation cannot be replayed",
                        "for the next. A person approving \"read this file\" approved one read.",
                    ]
                ),
                field(
                    "expiresAt",
                    named("number"),
                    true,
                    true,
                    &["Wall-clock deadline in epoch milliseconds, after which it is refused.",]
                ),
                field(
                    "mode",
                    named("SandboxMode"),
                    true,
                    true,
                    &["Mode the approval raises this call to."]
                ),
                field(
                    "entries",
                    entries(),
                    true,
                    true,
                    &["Entries the approval may add, including widening ones."]
                ),
                field(
                    "network",
                    named("NetworkMode"),
                    true,
                    true,
                    &["Network reach the approval raises this call to."]
                ),
                field(
                    "justification",
                    named("string"),
                    true,
                    true,
                    &["Free-text reason, carried for audit; never interpreted.",]
                ),
            ],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "SandboxApproval",
            docs: &[
                "An approval token. Structurally it is just its grant, but only a value minted",
                "by {@link approveSandboxEscalation} is accepted — a look-alike object, however",
                "carefully shaped, is refused.",
            ],
            generic: vec![],
            bases: vec![named("SandboxApprovalGrant")],
            members: vec![field("approved", TsType::Literal("true".to_owned()), true, false, &[])],
        }
    );
    hooks(module, &["approvals", "call"]);
    bridge(
        module,
        "approveSandboxEscalation",
        &[
            "Mint an approval. Call this only after the host has actually authorized the",
            "escalation; the SDK cannot tell an approved grant from a requested one, which",
            "is precisely why this call has to be the place the distinction is made.",
        ],
        Signature::new(
            vec![Parameter::required("grant", named("SandboxApprovalGrant"))],
            named("SandboxApproval"),
        ),
        "approveEscalation",
        named("SandboxApproval"),
    );
    emit_bridge(
        module,
        "isSandboxApproval",
        &["Whether a value is an approval this module minted."],
        Signature::new(vec![Parameter::required("value", named("unknown"))], named("boolean")),
        "isApproval",
        named("boolean"),
        Some("SandboxApproval"),
    );
    bridge(
        module,
        "isSandboxApprovalSpent",
        &["Whether a minted approval has already been used up."],
        Signature::new(
            vec![Parameter::required("approval", named("SandboxApproval"))],
            named("boolean"),
        ),
        "approvalSpent",
        named("boolean"),
    );
    bridge(
        module,
        "requireSandboxApproval",
        &[
            "Accept an approval, or refuse it loudly.",
            "@throws SandboxPolicyError when the value was not minted here — which is what",
            "  a forged approval arriving through a tool payload looks like.",
        ],
        Signature::new(
            vec![
                Parameter::required("value", named("unknown")),
                Parameter::optional("now", named("number")),
            ],
            named("SandboxApproval"),
        ),
        "requireApproval",
        named("SandboxApproval"),
    );
}

pub(in crate::facades::companions) fn fence(module: &mut Module) {
    link(module, false, &[Value("SandboxDeniedError")], "./errors.ts");
    link(module, false, &[Value("call")], "./internal/call.ts");
    runtime(module);
    link(module, false, &[Value("normalizePath")], "./path.ts");
    link(module, false, &[Type("SandboxPolicy")], "./policy.ts");
    link(module, false, &[Type("FsFence"), Type("PathResolver")], "./provider.ts");
    link(
        module,
        false,
        &[Value("grantLayers"), Type("WritableRootOptions")],
        "./roots.ts",
    );
    hooks(module, &["call", "grantLayers", "normalizePath", "SandboxDeniedError"]);
    bridge(
        module,
        "createFsFence",
        &[
            "Build the fence for one policy.",
            "@param policy - the same policy the process backends receive.",
            "@param resolver - filesystem facts used to defeat symlinked paths.",
            "@param options - platform temp roots and protected-subpath behaviour.",
        ],
        Signature::new(
            vec![
                Parameter::required("policy", named("SandboxPolicy")),
                Parameter::required("resolver", named("PathResolver")),
                Parameter::defaulted("options", named("WritableRootOptions"), DefaultValue::EmptyObject),
            ],
            named("FsFence"),
        ),
        "createFence",
        named("FsFence"),
    );
}

pub(in crate::facades::companions) fn policy(module: &mut Module) {
    link(
        module,
        false,
        &[Type("SandboxApproval"), Value("requireSandboxApproval")],
        "./approval.ts",
    );
    link(
        module,
        false,
        &[Type("FileSystemAccess"), Type("FileSystemEntry")],
        "./entries.ts",
    );
    link(
        module,
        false,
        &[
            Value("call"),
            Value("modeFact"),
            Value("modeInput"),
            Value("freeze"),
            Value("policyEntries"),
            Value("compiledChoice"),
            Value("withRestrictions"),
        ],
        "./internal/call.ts",
    );
    runtime(module);
    link(
        module,
        false,
        &[
            Value("isConfinedMode"),
            Type("ConfinedSandboxMode"),
            Type("SandboxMode"),
        ],
        "./mode.ts",
    );
    link(module, false, &[Type("NetworkMode")], "./network.ts");
    crate::companions::sandbox::policy::emit_0(module);
    hooks(module, &["call", "isConfinedMode", "modeFact"]);
    module.line(
        docs(
            &[
                "Resolve the complete policy for one capability call.",
                "",
                "Authority only ever decreases across untrusted inputs: the deployment default",
                "and the session's mode set a ceiling, a request may narrow beneath it, and a",
                "minted approval is the single path that raises it. A session cwd is its",
                "`workspace-write` boundary; the configured root is the fallback for agentless",
                "calls and sessions without a cwd.",
                "@param request - the calling session's untrusted ask, plus any approval.",
                "@param defaults - deployment mode, workspace root, and standing carve-outs.",
                "@throws SandboxPolicyError when a request tries to widen without an approval.",
            ],
            0,
        )
        .trim_end(),
    );
    module.line("export function resolveSandboxPolicy(request: SandboxPolicyRequest, defaults: SandboxPolicyDefaults): SandboxExecutionPolicy {");
    module.line("  const token = request.approval");
    module.line("  const approval = token === undefined ? undefined : requireSandboxApproval(token)");
    module.line("  const network = approval?.network");
    module.line("  const sessionMode = modeInput(request.sessionMode)");
    module.line("  const mode = modeInput(request.mode)");
    module.line("  const cwd = request.cwd");
    module.line("  const entries = request.entries");
    module.line("  const input = { sessionMode, mode, cwd, entries: policyEntries(entries),");
    module
        .line("    network: network == null ? modeInput(request.network) : undefined, sessionId: request.sessionId }");
    module.line("  const config = { mode: sessionMode == null ? modeInput(defaults.mode) : undefined, workspaceRoot: defaults.workspaceRoot,");
    module.line("    entries: policyEntries(defaults.entries), baseline: defaults.baseline,");
    module.line("    network: network == null ? modeInput(defaults.network) : undefined }");
    module.line(
        "  const prepared = approval === undefined && compiledChoice<SandboxExecutionPolicy>(defaults, input, config)",
    );
    module.line("  if (prepared) return prepared");
    module.line("  if (!approval && entries && input.sessionId === undefined && !config.entries) {");
    module.line("    return withRestrictions<SandboxExecutionPolicy>(entries, input, config)");
    module.line("  }");
    module.line(
        "  const grants = approval === undefined ? [] : [{ mode: approval.mode, network, entries: approval.entries }]",
    );
    module.line("  return freeze(call<SandboxExecutionPolicy>('resolveSandboxPolicy', input, config, ...grants))");
    module.line("}");
    bridge(
        module,
        "confiningPolicy",
        &[
            "Narrow a resolved policy to the confining shape a provider accepts.",
            "@returns the confining policy, or `undefined` under `danger-full-access`,",
            "  whose consumer spawns its original argv and never calls the provider.",
        ],
        Signature::new(
            vec![Parameter::required("policy", named("SandboxExecutionPolicy"))],
            TsType::Union(vec![named("SandboxPolicy"), named("undefined")]),
        ),
        "confiningPolicy",
        TsType::Union(vec![named("SandboxPolicy"), named("undefined")]),
    );
    bridge(
        module,
        "narrowPolicy",
        &[
            "Narrow a policy toward a stricter mode without widening it. Used where a",
            "consumer may tighten a caller's policy but must never loosen it.",
        ],
        Signature::new(
            vec![
                Parameter::required("policy", named("SandboxExecutionPolicy")),
                Parameter::required("mode", named("SandboxMode")),
            ],
            named("SandboxExecutionPolicy"),
        ),
        "narrowPolicy",
        named("SandboxExecutionPolicy"),
    );
}
