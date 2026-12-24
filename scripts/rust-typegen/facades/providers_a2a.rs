//! a2a facades: limits, cleanup evidence, endpoint and Agent Card checks, effect hosts,
//! integration operations and server helpers, all forwarding to the `a2aLinkJs('surface')` glue.

use super::super::{
    Binding::{Type, Value},
    Docs, Generic, Module, Parameter, Signature, link, named, quote,
};
use super::call_shape::{Arg, Call, Target};
use super::codex_surface::{comment, verbatim};
use super::copilot_calls::generic;

pub(super) type Params<'a> = &'a [(&'static str, &'static str)];

pub(super) fn signature(params: Params, result: &'static str) -> Signature {
    let params = params
        .iter()
        .map(|(name, ty)| (name.split(" = ").next().unwrap_or(name).trim_start_matches('-'), ty))
        .map(|(name, ty)| match name.strip_suffix('?') {
            Some(name) => Parameter::optional(name, named(ty)),
            None => Parameter::required(name, named(ty)),
        })
        .collect();
    Signature::new(params, named(result))
}

/// One element of the glue call's argument array.
#[derive(Clone, Copy)]
pub(super) enum Slot {
    /// The quoted action name.
    Action,
    /// Each parameter (and extra) in order, spread into the array.
    Params,
    /// The parameters (and extras) packed as one array.
    Packed,
    /// The hooks expression.
    Hooks,
    /// A literal expression such as `this` or `this.state`.
    Raw(&'static str),
}

/// How a surface is declared: an exported function, or a member of a class being emitted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Member {
    Function,
    Method,
    Getter,
    Setter,
    Constructor,
    /// A class field initialized by the glue call; the text holds its modifiers and name.
    Field(&'static str),
}

/// A forward to a runtime's `surface` glue; `extra` literals follow the parameters.
pub(super) struct Surface {
    bridge: (&'static str, &'static str),
    cast: Option<&'static str>,
    name: &'static str,
    docs: Docs,
    generic: bool,
    params: Vec<(&'static str, &'static str)>,
    extra: &'static [&'static str],
    result: &'static str,
    action: &'static str,
    operation: &'static str,
    slots: Vec<Slot>,
    hooks: Option<&'static str>,
    member: Member,
    flat: bool,
    bound: Option<&'static str>,
    type_name: &'static str,
    trailing_generics: &'static [&'static str],
    overloads: &'static [&'static str],
}

impl Surface {
    pub(super) fn new(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Self {
        let params = params.to_vec();
        let bridge = ("requireA2ARustRuntime", "a2aLinkJs");
        let slots = vec![Slot::Action, Slot::Packed];
        let member = Member::Function;
        Self {
            bridge,
            cast: None,
            name,
            docs: &[],
            generic: false,
            params,
            extra: &[],
            result,
            action,
            operation: "surface",
            slots,
            hooks: Some("hooks"),
            member,
            flat: false,
            bound: None,
            type_name: "T",
            trailing_generics: &[],
            overloads: &[],
        }
    }

    /// Forwards through another runtime accessor and bridge method; an empty accessor calls `method` itself.
    pub(super) fn bridge(mut self, accessor: &'static str, method: &'static str) -> Self {
        self.bridge = (accessor, method);
        self
    }

    /// Names the glue operation the action is routed under (`surface` by default).
    pub(super) fn operation(mut self, operation: &'static str) -> Self {
        self.operation = operation;
        self
    }

    /// Passes `hooks` as the third element of the glue's argument array (`coreJsGlue(op, args)`).
    pub(super) fn inline_hooks(self) -> Self {
        self.layout(&[Slot::Action, Slot::Packed, Slot::Hooks], None)
    }

    /// Lays out the argument array; `trailing` is the hooks expression passed after it, if any.
    pub(super) fn layout(mut self, slots: &[Slot], trailing: Option<&'static str>) -> Self {
        self.slots = slots.to_vec();
        if let Some(hooks) = trailing {
            self.hooks = Some(hooks);
        } else {
            self.hooks = None;
        }
        self
    }

    /// Casts the bridge reply to `ty` rather than the declared result (for type predicates).
    pub(super) fn cast(mut self, ty: &'static str) -> Self {
        self.cast = Some(ty);
        self
    }

    pub(super) fn docs(mut self, docs: Docs) -> Self {
        self.docs = docs;
        self
    }

    pub(super) fn generic(mut self) -> Self {
        self.generic = true;
        self
    }

    pub(super) fn extra(mut self, extra: &'static [&'static str]) -> Self {
        self.extra = extra;
        self
    }

    /// Passes the slots as separate arguments after the operation rather than as one array.
    pub(super) fn flat(mut self) -> Self {
        self.flat = true;
        self
    }

    /// Public overload signatures declared before the implementation, which stays out of the d.ts.
    pub(super) fn overloads(mut self, overloads: &'static [&'static str]) -> Self {
        self.overloads = overloads;
        self
    }

    /// Declares the surface as a method of the enclosing class.
    pub(super) fn method(mut self) -> Self {
        self.member = Member::Method;
        self
    }

    /// Declares the surface as a getter of the enclosing class.
    pub(super) fn getter(mut self) -> Self {
        self.member = Member::Getter;
        self
    }

    /// Makes the surface generic over `T extends bound`.
    pub(super) fn generic_bound(mut self, bound: &'static str) -> Self {
        self.generic = true;
        self.bound = Some(bound);
        self
    }

    /// Declares the surface as a setter of the enclosing class; its one parameter is the value.
    pub(super) fn setter(mut self) -> Self {
        self.member = Member::Setter;
        self
    }

    /// Declares the surface as a class field (`decl` holds its modifiers and name) set by the call.
    pub(super) fn field(mut self, decl: &'static str) -> Self {
        self.member = Member::Field(decl);
        self
    }

    /// Makes the surface generic over a type parameter with the given name.
    pub(super) fn type_param(mut self, name: &'static str) -> Self {
        self.generic = true;
        self.type_name = name;
        self
    }

    /// Adds unconstrained type parameters after the surface's first one.
    pub(super) fn trailing_generics(mut self, names: &'static [&'static str]) -> Self {
        self.trailing_generics = names;
        self
    }

    /// Declares the surface as the enclosing class's constructor.
    pub(super) fn constructor(mut self) -> Self {
        self.member = Member::Constructor;
        self
    }

    fn call(&self, hooks_in_array: &str) -> String {
        let names: Vec<&str> = self
            .params
            .iter()
            .map(|(name, _)| name.split(" = ").next().unwrap_or(name).trim_end_matches('?'))
            .filter(|name| !name.starts_with('-'))
            .chain(self.extra.iter().copied())
            .collect();
        let slots: Vec<String> = self
            .slots
            .iter()
            .filter_map(|slot| match slot {
                Slot::Action => Some(quote(self.action)),
                Slot::Params if names.is_empty() => None,
                Slot::Params => Some(names.join(", ")),
                Slot::Packed => Some(format!("[{}]", names.join(", "))),
                Slot::Hooks => Some(hooks_in_array.to_owned()),
                Slot::Raw(value) => Some((*value).to_owned()),
            })
            .collect();
        let (accessor, method) = self.bridge;
        let callee = if accessor.is_empty() {
            method.to_owned()
        } else {
            format!("{accessor}().{method}")
        };
        let trailing = self.hooks.map_or_else(String::new, |hooks| format!(", {hooks}"));
        let slots = slots.join(", ");
        let slots = if self.flat { slots } else { format!("[{slots}]") };
        if self.operation.is_empty() {
            return format!("{callee}({slots}{trailing})");
        }
        format!("{callee}({}, {slots}{trailing})", quote(self.operation))
    }

    pub(super) fn emit(self, module: &mut Module) {
        let mut signature = signature(&self.params, self.result);
        if self.generic {
            signature.generic = vec![Generic {
                constraint: self.bound.map(named),
                ..generic(self.type_name)
            }];
            signature
                .generic
                .extend(self.trailing_generics.iter().map(|name| generic(name)));
        }
        let call = self.call("hooks");
        let ty = self.cast.unwrap_or(self.result);
        let body = if self.result == "void" {
            call.clone()
        } else {
            format!("return {call} as {ty}")
        };
        let indent = if self.member == Member::Function { "" } else { "  " };
        comment(module, self.docs, indent.len());
        if let Member::Field(decl) = self.member {
            module.line(&format!("  {decl} = {call} as {ty}"));
            return;
        }
        if self.member == Member::Setter {
            let params = signature.parameters(module);
            module.line(&format!("  set {}({params}) {{", self.name));
            module.line(&format!("    {call}"));
            module.line("  }");
            return;
        }
        let rendered = signature.render(module);
        let rendered = with_defaults(module, &self.params, rendered);
        let line = match self.member {
            Member::Function => format!("export function {}{rendered} {{", self.name),
            Member::Method => format!("  {}{rendered} {{", self.name),
            Member::Getter => format!("  get {}{rendered} {{", self.name),
            Member::Setter | Member::Field(_) => return,
            Member::Constructor => {
                let params = signature.parameters(module);
                let params = with_defaults(module, &self.params, params);
                format!("  constructor({params}) {{")
            }
        };
        for overload in self.overloads {
            module.line(&format!("{indent}{overload}"));
        }
        module.line(&line);
        module.line(&format!("{indent}  {body}"));
        module.line(&format!("{indent}}}"));
    }
}

/// Appends each `name = value` parameter's default after its rendered declaration.
fn with_defaults(module: &mut Module, params: &[(&'static str, &'static str)], rendered: String) -> String {
    params.iter().fold(rendered, |rendered, (name, ty)| {
        let Some((name, value)) = name.split_once(" = ") else {
            return rendered;
        };
        let piece = signature(&[(name, ty)], "void").parameters(module);
        rendered.replacen(&piece, &format!("{piece} = {value}"), 1)
    })
}

/// An exported class whose members each forward one glue call.
pub(super) fn glue_class(module: &mut Module, header: &str, members: Vec<Surface>) {
    declared_class(module, header, &[], members);
}

/// A glue class that first declares the fields its glue constructor sets.
pub(super) fn declared_class(module: &mut Module, header: &str, fields: &[&str], members: Vec<Surface>) {
    module.line(&format!("export class {header} {{"));
    for field in fields {
        module.line(&format!("  declare {field}"));
    }
    for member in members {
        member.emit(module);
    }
    module.line("}");
}

pub(super) fn surfaces(module: &mut Module, items: Vec<Surface>) {
    for item in items {
        item.emit(module);
    }
}

/// A direct call of `function`: the parameters between optional leading and trailing literals.
pub(super) fn forward(
    module: &mut Module,
    (name, function): (&'static str, &'static str),
    (params, result): (Params, &'static str),
    around: [Option<&'static str>; 2],
) {
    let [lead, trail] = around;
    let mut args: Vec<Arg> = lead.into_iter().map(Arg::Ref).collect();
    args.extend(params.iter().map(|(name, _)| Arg::Ref(name)));
    args.extend(trail.map(Arg::Ref));
    Call {
        name,
        docs: &[],
        signature: signature(params, result),
        target: Target::Function(function),
        args,
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn hooks(module: &mut Module, names: &[&str]) {
    module.line(&format!("const hooks = {{ {} }}", names.join(", ")));
}

fn runtime(module: &mut Module, path: &str) {
    link(module, false, &[Value("requireA2ARustRuntime")], path);
}

pub(super) fn limits(module: &mut Module) {
    runtime(module, "../internal/rust-runtime/index.ts");
    comment(
        module,
        &["Largest delay a timer honors: the default deadline, meaning none in practice; hosts opt in to less."],
        0,
    );
    module.line("export const A2A_NO_DEADLINE_MS = 2_147_483_647");
    hooks(module, &[]);
    surfaces(
        module,
        vec![
            Surface::new(
                "defaultLimit",
                &[
                    ("value", "number | undefined"),
                    ("fallback", "number"),
                    ("label", "string"),
                ],
                "number",
                "defaultLimit",
            ),
            Surface::new(
                "positiveInteger",
                &[("value", "number"), ("label", "string")],
                "number",
                "positiveInteger",
            ),
        ],
    );
}

pub(super) fn cleanup_report(module: &mut Module) {
    link(module, false, &[Type("SupportSafeError")], "@alvin0/ai-agent-sdk-core");
    runtime(module, "../internal/rust-runtime/index.ts");
    verbatim(
        module,
        "export const NO_USAGE = Object.freeze({ logicalCalls: 0, attempts: 0, complete: 0, partial: 0,
  estimated: 0, missing: 0, notApplicable: 0, possiblyBilledAttemptsWithoutUsage: 0 })",
    );
    hooks(module, &["NO_USAGE"]);
    let params = &[("code", "string"), ("stage", "string"), ("message", "string")];
    let docs: Docs = &["Build static metadata-only teardown evidence without retaining the thrown value."];
    Surface::new("cleanupFailure", params, "SupportSafeError", "cleanupFailure")
        .docs(docs)
        .emit(module);
}

pub(super) fn endpoint(module: &mut Module) {
    runtime(module, "./rust-runtime/index.ts");
    hooks(module, &[]);
    let options = "{ requireHttps?: boolean | undefined; allowedOrigins?: readonly string[] | undefined; allowPrivateNetwork?: boolean | undefined }";
    let params = &[
        ("url", "URL"),
        ("options", options),
        ("label", "'endpoint' | 'interface'"),
    ];
    Surface::new("endpointUrl", params, "URL", "endpointUrl").emit(module);
}

pub(super) fn values(module: &mut Module) {
    link(
        module,
        false,
        &[Value("callA2AKey")],
        "../internal/rust-runtime/index.ts",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    module.line("export { raceWithSignal } from '../internal/race.ts'");
    hooks(module, &[]);
    forward(
        module,
        ("nonEmpty", "callA2AKey"),
        (&[("value", "unknown"), ("label", "string")], "string"),
        [None, None],
    );
    surfaces(
        module,
        vec![
            Surface::new("utf8Bytes", &[("value", "string")], "number", "utf8Bytes"),
            Surface::new("byteLength", &[("value", "unknown")], "number", "byteLength").extra(&["true"]),
        ],
    );
}

pub(super) fn effect(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    runtime(module, "./rust-runtime/index.ts");
    hooks(module, &["ModelAdapter", "requireA2ARustRuntime"]);
    let docs: Docs = &["Keep the callback result in the host so protocol objects retain their identity."];
    let run = &[
        ("name", "string"),
        ("invoke", "() => T | Promise<T>"),
        ("signal?", "AbortSignal"),
    ];
    module.line("export { raceWithSignal } from './race.ts'");
    Surface::new("runA2AEffect", run, "Promise<T>", "runEffect")
        .docs(docs)
        .generic()
        .emit(module);
}

pub(super) fn effect_host(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Type("RustTask")], "./rust-runtime/index.ts");
    runtime(module, "./rust-runtime/index.ts");
    verbatim(
        module,
        "type Callback = (payload: unknown, signal: AbortSignal) => unknown
export type A2AErrorCallback = (error: unknown) => unknown
export type A2AErrorEffect = (payload: unknown, signal: AbortSignal, resolve: (value: unknown) => unknown) => unknown
interface Options {
  signal?: AbortSignal
  errorCallbacks?: ReadonlyMap<string, A2AErrorEffect>
}
type RunTask = (task: RustTask, callbacks: ReadonlyMap<string, Callback>, options: Options) => Promise<unknown>",
    );
    hooks(module, &["ModelAdapter"]);
    Surface::new("a2aEffectHost", &[], "RunTask", "effectHost").emit(module);
}

pub(super) fn execution_host(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Type("A2AErrorCallback")], "../internal/effect-host.ts");
    runtime(module, "../internal/rust-runtime/index.ts");
    hooks(module, &["ModelAdapter", "requireA2ARustRuntime"]);
    let params = &[
        ("callbacks", "ReadonlyMap<string, () => unknown>"),
        ("failures", "ReadonlyMap<string, A2AErrorCallback>"),
    ];
    Surface::new("runA2AExecution", params, "Promise<void>", "execution").emit(module);
}

pub(super) fn integration_operation(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    verbatim(
        module,
        "export const A2A_INTEGRATION_OPERATIONS = Object.freeze({
  'a2a-client-link': Object.freeze(['agent-card-resolve', 'link', 'send', 'stream', 'unlink']),
  'a2a-server': Object.freeze(['request', 'execute', 'cancel', 'dispose']),
} as const)",
    );
    crate::companions::a2a::common_integration_operation::emit_0(module);
    hooks(module, &["ModelAdapter"]);
    let begin = &[
        ("logger", "SdkLogger | undefined"),
        ("family", "A2AIntegrationFamily"),
        ("operation", "A2AIntegrationOperationName"),
    ];
    surfaces(
        module,
        vec![
            Surface::new(
                "beginA2AIntegrationOperation",
                begin,
                "ReturnType<Host['begin']>",
                "begin",
            ),
            Surface::new("a2aErrorCode", &[("error", "unknown")], "string", "errorCode"),
            Surface::new(
                "a2aIntegrationChildLogger",
                &[("logger", "SdkLogger | undefined"), ("scope", "string")],
                "SdkLogger | undefined",
                "child",
            ),
        ],
    );
}

pub(super) fn operations(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    hooks(module, &["ModelAdapter"]);
    let result = "{ success(): void; abort(): void; fail(code: string): void }";
    Surface::new(
        "executionOperations",
        &[("logger", "SdkLogger | undefined")],
        result,
        "operations",
    )
    .emit(module);
}

pub(super) fn session_options(module: &mut Module) {
    link(
        module,
        false,
        &[Type("AgentSessionOptions")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    hooks(module, &[]);
    let options = "Omit<AgentSessionOptions, 'conversationId' | 'registry'>";
    Surface::new(
        "snapshotSessionOptions",
        &[("options", options)],
        options,
        "sessionOptions",
    )
    .emit(module);
}

pub(super) fn content(module: &mut Module) {
    link(module, false, &[Type("Part")], "@a2a-js/sdk");
    link(module, false, &[Type("ContentBlock")], "@alvin0/ai-agent-sdk-core");
    runtime(module, "../internal/rust-runtime/index.ts");
    hooks(module, &[]);
    Surface::new(
        "partsToContent",
        &[("parts", "readonly Part[]")],
        "ContentBlock[]",
        "partsToContent",
    )
    .emit(module);
}

pub(super) fn support(module: &mut Module) {
    link(
        module,
        false,
        &[Value("callA2AKey")],
        "../internal/rust-runtime/index.ts",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    link(
        module,
        false,
        &[
            Value("Role"),
            Value("TaskState"),
            Type("Message as A2AMessage"),
            Type("Task"),
        ],
        "@a2a-js/sdk",
    );
    link(module, false, &[Type("RequestContext")], "@a2a-js/sdk/server");
    link(
        module,
        false,
        &[Type("SupportSafeError"), Type("ModelRegistry")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("NO_USAGE")], "../common/cleanup-report.ts");
    link(module, false, &[Type("A2ADisposeReport")], "./types.ts");
    module.line("export { abortable } from '../internal/race.ts'");
    hooks(module, &["Role", "TaskState", "NO_USAGE"]);
    let context = &[("context", "RequestContext")];
    let phase = "'working' | 'completed' | 'failed' | 'canceled'";
    let dispose = &[
        ("status", "A2ADisposeReport['status']"),
        ("alreadyDisposed", "boolean"),
        ("error?", "SupportSafeError"),
    ];
    surfaces(
        module,
        vec![
            Surface::new("initialTask", context, "Task", "initialTask"),
            Surface::new(
                "taskIdentity",
                context,
                "Pick<RequestContext, 'contextId' | 'taskId'>",
                "taskIdentity",
            ),
            Surface::new(
                "status",
                &[("phase", phase), ("message?", "A2AMessage")],
                "NonNullable<Task['status']>",
                "status",
            ),
            Surface::new(
                "agentMessage",
                &[("context", "RequestContext"), ("text", "string")],
                "A2AMessage",
                "agentMessage",
            ),
            Surface::new(
                "requiredRegistry",
                &[("registry", "ModelRegistry | undefined")],
                "ModelRegistry",
                "requiredRegistry",
            ),
            Surface::new("errorMessage", &[("error", "unknown")], "string", "errorMessage"),
        ],
    );
    forward(
        module,
        ("boundedKey", "callA2AKey"),
        (&[("value", "unknown"), ("label", "string")], "string"),
        [None, Some("true")],
    );
    surfaces(
        module,
        vec![
            Surface::new("utf8Bytes", &[("value", "string")], "number", "utf8Bytes"),
            Surface::new("byteLength", &[("value", "unknown")], "number", "byteLength").extra(&["false"]),
            Surface::new(
                "scopedConversationId",
                &[("sessionKey", "string")],
                "Promise<string>",
                "conversationId",
            ),
            Surface::new("disposeReport", dispose, "A2ADisposeReport", "disposeReport"),
        ],
    );
}

pub(super) fn run_session(module: &mut Module) {
    link(module, false, &[Value("runA2AEffect")], "../internal/effect.ts");
    runtime(module, "../internal/rust-runtime/index.ts");
    link(
        module,
        false,
        &[Value("AgentEvent"), Type("RequestContext"), Type("ExecutionEventBus")],
        "@a2a-js/sdk/server",
    );
    link(module, false, &[Value("Role")], "@a2a-js/sdk");
    link(
        module,
        false,
        &[Value("createUserMessage")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Type("AgentSession")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    hooks(module, &["runA2AEffect", "createUserMessage", "AgentEvent", "Role"]);
    let execution =
        "{ context: RequestContext; eventBus: ExecutionEventBus; session: AgentSession; taskSignal: AbortSignal }";
    let params = &[
        ("execution", execution),
        ("options", "{ maxOutputBytes: number; agentName: string }"),
    ];
    Surface::new("runSession", params, "Promise<void>", "runSession").emit(module);
}

pub(super) fn factory(module: &mut Module) {
    link(module, false, &[Type("AgentCard")], "@a2a-js/sdk");
    link(
        module,
        false,
        &[
            Value("DefaultRequestHandler"),
            Value("InMemoryTaskStore"),
            Type("TaskStore"),
        ],
        "@a2a-js/sdk/server",
    );
    link(module, false, &[Value("DefinedAgentA2AExecutor")], "./executor.ts");
    link(module, false, &[Type("DefinedAgentA2AExecutorOptions")], "./types.ts");
    runtime(module, "../internal/rust-runtime/index.ts");
    verbatim(
        module,
        "export interface DefinedAgentA2AServerOptions extends DefinedAgentA2AExecutorOptions {
  readonly agentCard: AgentCard
  readonly taskStore?: TaskStore
}

export interface DefinedAgentA2AServer {
  readonly agentCard: AgentCard
  readonly executor: DefinedAgentA2AExecutor
  readonly taskStore: TaskStore
  readonly requestHandler: DefaultRequestHandler
}",
    );
    hooks(
        module,
        &["InMemoryTaskStore", "DefinedAgentA2AExecutor", "DefaultRequestHandler"],
    );
    let docs: Docs = &["Assemble the transport-neutral official A2A server components."];
    let params = &[("options", "DefinedAgentA2AServerOptions")];
    Surface::new(
        "createDefinedAgentA2AServer",
        params,
        "DefinedAgentA2AServer",
        "createServer",
    )
    .docs(docs)
    .emit(module);
}

pub(super) fn agent_card(module: &mut Module) {
    runtime(module, "../internal/rust-runtime/index.ts");
    let sdk = [
        Value("A2A_PROTOCOL_VERSION"),
        Type("AgentCard"),
        Type("AgentProvider"),
        Type("SecurityRequirement"),
        Type("SecurityScheme"),
    ];
    link(module, false, &sdk, "@a2a-js/sdk");
    link(
        module,
        false,
        &[Type("DefinedAgent")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    crate::companions::a2a::server_agent_card::emit_0(module);
    hooks(module, &["A2A_PROTOCOL_VERSION"]);
    let card = &[("agent", "DefinedAgent"), ("options", "AgentCardFromDefinitionOptions")];
    let security = &[
        ("schemes", "Record<string, SecurityScheme>"),
        ("requirements", "readonly SecurityRequirement[]"),
    ];
    surfaces(
        module,
        vec![
            Surface::new("createAgentCardFromDefinition", card, "AgentCard", "agentCard"),
            Surface::new("assertSecurityRequirements", security, "void", "security"),
        ],
    );
}

pub(super) fn link_helpers(module: &mut Module) {
    link(module, false, &[Value("RustJsonRpcFactory")], "./rpc-transport.ts");
    link(
        module,
        false,
        &[Value("ClientFactory"), Value("RestTransportFactory")],
        "@a2a-js/sdk/client",
    );
    link(module, false, &[Type("SupportSafeError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("A2AAgentLinkOptions"), Type("A2AUnlinkReport")],
        "./types.ts",
    );
    link(module, false, &[Value("NO_USAGE")], "../common/cleanup-report.ts");
    runtime(module, "../internal/rust-runtime/index.ts");
    hooks(
        module,
        &[
            "NO_USAGE",
            "RustJsonRpcFactory",
            "RestTransportFactory",
            "ClientFactory",
        ],
    );
    let unlink = &[
        ("status", "A2AUnlinkReport['status']"),
        ("alreadyUnlinked", "boolean"),
        ("error?", "SupportSafeError"),
    ];
    surfaces(
        module,
        vec![
            Surface::new("unlinkReport", unlink, "A2AUnlinkReport", "unlinkReport"),
            Surface::new(
                "defaultFactory",
                &[("options", "A2AAgentLinkOptions")],
                "ClientFactory",
                "defaultFactory",
            ),
        ],
    );
}

pub(super) fn endpoints(module: &mut Module) {
    link(module, false, &[Value("callA2A")], "../internal/rust-runtime/index.ts");
    runtime(module, "../internal/rust-runtime/index.ts");
    link(module, false, &[Type("AgentCard")], "@a2a-js/sdk");
    link(
        module,
        false,
        &[Value("detachedFrozen"), Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("fetchA2AEndpoint")], "./http-redirect.ts");
    link(module, false, &[Type("A2AAgentLinkOptions")], "./types.ts");
    link(module, false, &[Value("createA2AScope")], "../common/deadline.ts");
    link(module, false, &[Value("boundedA2AResponse")], "./response-body.ts");
    hooks(
        module,
        &[
            "detachedFrozen",
            "waitForSettlement",
            "fetchA2AEndpoint",
            "createA2AScope",
            "boundedA2AResponse",
        ],
    );
    let options = ("options", "A2AAgentLinkOptions");
    surfaces(
        module,
        vec![
            Surface::new(
                "validateAgentCard",
                &[("card", "AgentCard"), options],
                "void",
                "validateAgentCard",
            ),
            Surface::new(
                "snapshotLinkOptions",
                &[options],
                "A2AAgentLinkOptions",
                "snapshotLinkOptions",
            ),
            Surface::new(
                "validateEndpoint",
                &[("value", "string"), options],
                "URL",
                "validateEndpoint",
            ),
            Surface::new(
                "endpointFetch",
                &[("baseFetch", "typeof fetch"), options],
                "typeof fetch",
                "endpointFetch",
            ),
        ],
    );
    forward(
        module,
        ("isPrivateHostname", "callA2A"),
        (&[("value", "string")], "boolean"),
        [Some("'privateHostname'"), None],
    );
}

pub(super) fn stream(module: &mut Module) {
    link(
        module,
        false,
        &[Type("SendMessageRequest"), Type("StreamResponse")],
        "@a2a-js/sdk",
    );
    link(
        module,
        false,
        &[Type("Client"), Type("RequestOptions")],
        "@a2a-js/sdk/client",
    );
    link(
        module,
        false,
        &[Type("LinkedAgentResult")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    runtime(module, "../internal/rust-runtime/index.ts");
    link(module, false, &[Value("drainStream")], "./io.ts");
    verbatim(
        module,
        "interface StreamLimits {
  maxStreamEvents: number; maxStreamBytes: number; teardownTimeoutMs: number
  onStreamEvent: ((event: StreamResponse) => void) | undefined
}",
    );
    hooks(module, &["drainStream"]);
    let params = &[
        ("client", "Client"),
        ("request", "SendMessageRequest"),
        ("options", "RequestOptions"),
        ("limits", "StreamLimits"),
    ];
    Surface::new("sendStreaming", params, "Promise<LinkedAgentResult>", "sendStreaming").emit(module);
}
