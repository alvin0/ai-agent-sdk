//! Session glue facades: every body is one `agentGlue('sessionSupport', ...)` forward.

use super::super::{Binding, Generic, Module, Parameter, Signature, Type, applied, field, link, named};
use super::shape::{FunctionKind, Invoke, Packet, constant_hooks, forward};
use crate::render::{Argument, Declaration, Item};

const GLUE: Invoke = Invoke::Local("agentGlue");

/// `import { type X }` keeps the module load that `import type` would erase; evaluation order depends on it.
fn retained_types(module: &mut Module, names: &[&str], path: &str) {
    let names = names.iter().map(|name| format!("type {name}")).collect::<Vec<_>>();
    module.import("import", &names.iter().map(String::as_str).collect::<Vec<_>>(), path);
}

fn glue_link(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("agentGlue")],
        "../../agent/mode/glue.ts",
    );
}

/// `agentGlue('sessionSupport', [operation, ...args], hooks())`.
fn session(
    module: &mut Module,
    (name, kind): (&'static str, FunctionKind),
    signature: Signature,
    packet: &'static [Packet],
) {
    let values = [
        Packet::Operation("sessionSupport"),
        Packet::List(packet),
        Packet::Factory("hooks"),
    ];
    forward(module, name, kind, signature, vec![], &[], GLUE, &values);
}

fn readonly_tools() -> Type {
    Type::Array(Box::new(applied("ToolDefinition", vec![named("any")])), true)
}

struct Deferred;
impl Declaration for Deferred {
    fn declaration() -> Item {
        let callback = |name, ty| {
            Type::Callback(
                vec![Argument {
                    rest: false,
                    name,
                    optional: false,
                    ty,
                }],
                Box::new(named("void")),
            )
        };
        Item::Interface {
            exported: true,
            name: "Deferred",
            docs: &[],
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            bases: vec![],
            members: vec![
                field("promise", applied("Promise", vec![named("T")]), true, false, &[]),
                field("resolve", callback("value", named("T")), true, false, &[]),
                field("reject", callback("error", named("unknown")), true, false, &[]),
            ],
        }
    }
}

pub(super) fn rust_host_agent_session_common(module: &mut Module) {
    glue_link(module);
    link(module, false, &[Binding::Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Binding::Value("systemRandomId")],
        "../../platform/adapter.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ToolDefinition")],
        "../../agent/tool/definition.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("ToolRegistry"), Binding::Type("ToolCatalog")],
        "../../agent/tool/registry.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("createTextMessage"),
            Binding::Value("freezeMessage"),
            Binding::Type("Message"),
            Binding::Type("UserMessage"),
        ],
        "../../message/index.ts",
    );
    retained_types(module, &["AgentInput"], "../../agent/define/session-contract.ts");
    link(
        module,
        true,
        &[Binding::Value("messageOf"), Binding::Value("errorCodeOf")],
        "../../errors/thrown-value.ts",
    );
    constant_hooks(
        module,
        "hooks",
        &[
            ("agentPolicy", Packet::Argument("agentPolicy")),
            ("systemRandomId", Packet::Argument("systemRandomId")),
            ("ToolRegistry", Packet::Argument("ToolRegistry")),
            ("createTextMessage", Packet::Argument("createTextMessage")),
            ("freezeMessage", Packet::Argument("freezeMessage")),
        ],
        true,
    );
    let maybe = |name| Type::Union(vec![named(name), named("undefined")]);
    session(
        module,
        ("conversationId", FunctionKind::Sync),
        Signature::new(vec![Parameter::required("value", maybe("string"))], named("string")),
        &[Packet::Operation("conversationId"), Packet::Argument("value")],
    );
    session(
        module,
        ("newConversationId", FunctionKind::Sync),
        Signature::new(vec![], named("string")),
        &[Packet::Operation("newConversationId")],
    );
    session(
        module,
        ("userMessage", FunctionKind::Sync),
        Signature::new(
            vec![Parameter::required("input", named("AgentInput"))],
            named("UserMessage"),
        ),
        &[Packet::Operation("userMessage"), Packet::Argument("input")],
    );
    session(
        module,
        ("isUserMessage", FunctionKind::Sync),
        Signature::new(vec![Parameter::required("message", named("Message"))], named("boolean")),
        &[Packet::Operation("isUserMessage"), Packet::Argument("message")],
    );
    module.item::<Deferred>();
    let mut deferred = Signature::new(vec![], applied("Deferred", vec![named("T")]));
    deferred.generic = vec![Generic {
        name: "T",
        constraint: None,
        default: None,
    }];
    session(
        module,
        ("deferred", FunctionKind::Sync),
        deferred,
        &[Packet::Operation("deferred")],
    );
    let additional = Type::Union(vec![named("ToolCatalog"), readonly_tools(), named("undefined")]);
    session(
        module,
        ("toolCatalog", FunctionKind::Sync),
        Signature::new(
            vec![
                Parameter::required("defined", readonly_tools()),
                Parameter::required("additional", additional),
                Parameter::optional("generated", readonly_tools()),
            ],
            maybe("ToolRegistry"),
        ),
        &[
            Packet::Operation("toolCatalog"),
            Packet::Argument("defined"),
            Packet::Argument("additional"),
            Packet::Argument("generated"),
        ],
    );
}

fn emitter() -> Type {
    let event = vec![input("event", named("AgentRunEvent"))];
    Type::Callback(event, Box::new(applied("Promise", vec![named("void")])))
}

fn alias(name: &'static str, ty: Type) -> Item {
    Item::Alias {
        exported: false,
        name,
        docs: &[],
        generic: vec![],
        ty,
    }
}

fn input(name: &'static str, ty: Type) -> Argument {
    Argument {
        rest: false,
        name,
        optional: false,
        ty,
    }
}

struct EmitterAlias;
impl Declaration for EmitterAlias {
    fn declaration() -> Item {
        alias("Emitter", emitter())
    }
}

struct DriverAlias;
impl Declaration for DriverAlias {
    fn declaration() -> Item {
        let inputs = vec![
            input("options", named("RunAgentOptions")),
            input("signal", named("AbortSignal")),
            input("emit", named("Emitter")),
        ];
        alias(
            "Driver",
            Type::Callback(inputs, Box::new(applied("Promise", vec![named("void")]))),
        )
    }
}

pub(super) fn rust_host_agent_hook_run(module: &mut Module) {
    glue_link(module);
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    link(module, false, &[Binding::Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Binding::Type("AgentRunEvent"), Binding::Type("RunAgentOptions")],
        "../../agent/mode/run-agent.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("hookError"),
            Binding::Value("LifecycleRegistry"),
            Binding::Value("LifecycleScope"),
        ],
        "./agent-hook-registry.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("finishWorkerLifecycle")],
        "../../agent/hooks/adapters.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("beginStandaloneLifecycle"),
            Binding::Value("endStandaloneLifecycle"),
        ],
        "../../agent/hooks/session.ts",
    );
    module.item::<EmitterAlias>();
    module.item::<DriverAlias>();
    constant_hooks(
        module,
        "hooks",
        &[
            ("agentPolicy", Packet::Argument("agentPolicy")),
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            ("hookError", Packet::Argument("hookError")),
            ("LifecycleRegistry", Packet::Argument("LifecycleRegistry")),
            ("LifecycleScope", Packet::Argument("LifecycleScope")),
            ("finishWorkerLifecycle", Packet::Argument("finishWorkerLifecycle")),
            ("beginStandaloneLifecycle", Packet::Argument("beginStandaloneLifecycle")),
            ("endStandaloneLifecycle", Packet::Argument("endStandaloneLifecycle")),
        ],
        true,
    );
    session(
        module,
        ("driveWithLifecycle", FunctionKind::Sync),
        Signature::new(
            vec![
                Parameter::required("options", named("RunAgentOptions")),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required("emit", named("Emitter")),
                Parameter::required("drive", named("Driver")),
            ],
            applied("Promise", vec![named("void")]),
        ),
        &[
            Packet::Operation("driveLifecycle"),
            Packet::Argument("options"),
            Packet::Argument("signal"),
            Packet::Argument("emit"),
            Packet::Argument("drive"),
        ],
    );
}

pub(super) fn rust_host_agent_session_compaction(module: &mut Module) {
    glue_link(module);
    link(
        module,
        false,
        &[
            Binding::Type("RuntimeCompactionInput"),
            Binding::Type("RuntimeCompactionOutcome"),
        ],
        "./agent-session-runtime-compaction.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    constant_hooks(
        module,
        "hooks",
        &[("agentDefinitionTask", Packet::Argument("agentDefinitionTask"))],
        true,
    );
    session(
        module,
        ("runRuntimeCompaction", FunctionKind::Sync),
        Signature::new(
            vec![Parameter::required("input", named("RuntimeCompactionInput"))],
            applied("Promise", vec![named("RuntimeCompactionOutcome")]),
        ),
        &[Packet::Operation("compact"), Packet::Argument("input")],
    );
}
