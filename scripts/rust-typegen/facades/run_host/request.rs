//! Adapter and publication schemas. Keys are explicit because an absent
//! optional field and an own undefined field are distinguishable to adapters.
//! Preserve repeated accessor reads on the two caller surfaces.
use super::{Module, quote};

#[derive(Clone, Copy)]
enum Read {
    Always,
    Defined,
    Nonempty,
    Flag(&'static str),
    Present,
    HasItems,
    RequiredItems,
    Names,
    Default(&'static str),
}

#[derive(Clone, Copy)]
struct Field(&'static str, &'static str, Read);
use Read::*;

impl Field {
    fn emit(self, m: &mut Module) {
        let Self(key, source, read) = self;
        assert!(
            source
                .split('.')
                .all(|part| part.trim_end_matches('?').chars().all(|c| c.is_ascii_alphanumeric()))
        );
        let expression = match read {
            Defined | Nonempty => {
                let check = if matches!(read, Defined) {
                    " === undefined"
                } else {
                    ".length === 0"
                };
                m.line(&format!("    ...({source}{check} ? {{}} : {{ {key}: {source} }}),"));
                return;
            }
            Always => source.to_owned(),
            Flag(value) => format!("{source} === {} ? true : undefined", quote(value)),
            Present => format!("{source} === undefined ? undefined : true"),
            RequiredItems => format!("{source}.length > 0 ? true : undefined"),
            HasItems => format!("{source}?.length ? true : undefined"),
            Names => format!("{source}.map(tool => tool.name)"),
            Default(fallback) => format!("{source} ?? {}", quote(fallback)),
        };
        m.line(&format!("    {key}: {expression},"));
    }
}

const CHOICE: Field = Field("toolChoice", "options.toolChoice", Defined);
const FORMAT: Field = Field("outputFormat", "options.outputFormat", Defined);
const IMAGE: Field = Field("imagePolicy", "options.imagePolicy", Defined);
const DOCUMENT: Field = Field("documentPolicy", "options.documentPolicy", Defined);
const TOOLS: Field = Field("tools", "tools", Nonempty);
const SIGNAL: Field = Field("signal", "signal", Always);
const FORCED: Field = Field("forcedSystem", "forcedSystem", Always);
const NAMES: Field = Field("tools", "schemas", Names);
const TRACE_PARENT: Field = Field("parentSpanId", "options.trace?.parentSpanId", Always);

struct Shape {
    name: &'static str,
    inputs: &'static str,
    output: &'static str,
    base: Option<&'static str>,
    fields: &'static [Field],
}
const SHAPES: &[Shape] = &[
    Shape {
        name: "peerMetadata",
        inputs: "name: string, session: TeamSessionPort, options?: TeamMemberAttachmentOptions",
        output: "",
        base: None,
        fields: &[
            Field("name", "name", Always),
            Field("agentId", "session.definition.id", Always),
            Field("description", "options?.description", Always),
        ],
    },
    Shape {
        name: "sentMessage",
        inputs: "message: AgentMessageRecord",
        output: "SendAgentMessageResult",
        base: None,
        fields: &[
            Field("messageId", "message.id", Always),
            Field("delivery", "message.delivery", Always),
            Field("status", "message.status", Always),
            Field("target", "message.target", Always),
            Field("result", "message.result", Defined),
        ],
    },
    Shape {
        name: "workerLimits",
        inputs: "options: ManagedAgentTeamOptions",
        output: "",
        base: None,
        fields: &[
            Field("leadAgentId", "options.lead.id", Always),
            Field("maxWorkers", "options.maxWorkers", Always),
            Field("depth", "options.depth", Always),
            Field("maxDepth", "options.maxDepth", Always),
            Field("maxQueued", "options.maxQueued", Always),
            Field("maxRetainedWorkers", "options.maxRetainedWorkers", Always),
            Field("maxPendingInputs", "options.maxPendingInputs", Always),
            Field("maxTaskBytes", "options.maxTaskBytes", Always),
            Field("maxDependencyReportBytes", "options.maxDependencyReportBytes", Always),
            Field("workerTimeoutMs", "options.workerTimeoutMs", Always),
            Field("maxSpecialtyBytes", "options.maxSpecialtyBytes", Always),
            Field("spawnTimeoutMs", "options.spawnTimeoutMs", Always),
        ],
    },
    Shape {
        name: "memberRequest",
        inputs: "definition: AgentDefinition, config: SessionCallConfig, system: string, tools: ModelToolSchema[], signal: AbortSignal",
        output: "", base: Some("config"),
        fields: &[Field("system","system",Always), TOOLS, Field("toolChoice","definition.toolChoice",Defined),
            Field("outputFormat","definition.outputFormat",Defined), SIGNAL],
    },
    Shape {
        name: "memberTrace",
        inputs: "member: { agentId: string; conversationId: string }, request: Request, schemas: ModelToolSchema[]",
        output: "Trace", base: None,
        fields: &[Field("agentId","member.agentId",Always), Field("conversationId","member.conversationId",Always),
            Field("system","request.system",Always), NAMES],
    },
    Shape {
        name: "sessionRequest",
        inputs: "definition: AgentDefinition, options: AgentInvocationOptions, config: SessionCallConfig, system: string, tools: ModelToolSchema[], format: GenerateOptions['outputFormat'], signal: AbortSignal",
        output: "Request",
        base: Some("config"),
        fields: &[
            Field("system", "system", Nonempty),
            TOOLS,
            Field("toolChoice", "definition.toolChoice", Defined),
            IMAGE,
            DOCUMENT,
            Field("outputFormat", "format", Defined),
            SIGNAL,
        ],
    },
    Shape {
        name: "turnRequest",
        inputs: "options: RunTurnOptions, system: string | undefined, tools: ModelToolSchema[], signal: AbortSignal",
        output: "Request",
        base: Some("options.config"),
        fields: &[
            Field("system", "system", Defined),
            TOOLS,
            CHOICE,
            FORMAT,
            IMAGE,
            DOCUMENT,
            SIGNAL,
        ],
    },
    Shape {
        name: "sessionTrace",
        inputs: "definition: AgentDefinition, owner: AgentSession, request: Request, forcedSystem: string | undefined, schemas: ToolSchema[]",
        output: "Trace",
        base: None,
        fields: &[
            Field("agentId", "definition.id", Always),
            Field("conversationId", "owner.conversationId", Always),
            Field("system", "request.system", Always),
            FORCED,
            Field("parentSpanId", "owner.options.trace?.parentSpanId", Always),
            Field("reasoningEffort", "request.reasoningEffort", Always),
            Field("toolChoice", "definition.toolChoice", Always),
            NAMES,
        ],
    },
    Shape {
        name: "turnTrace",
        inputs: "options: RunTurnOptions, system: string | undefined, forcedSystem: string | undefined, schemas: ToolSchema[], surface: Trace['surface']",
        output: "Trace",
        base: None,
        fields: &[
            Field("agentId", "options.trace?.agentId", Default("agent")),
            Field("conversationId", "options.trace?.conversationId", Always),
            Field("agentName", "options.trace?.agentName", Always),
            TRACE_PARENT,
            Field("system", "system", Always),
            FORCED,
            NAMES,
            Field("surface", "surface", Always),
            Field("reasoningEffort", "options.config.reasoningEffort", Always),
            Field("toolChoice", "options.toolChoice", Always),
        ],
    },
    Shape {
        name: "toolSchema",
        inputs: "tool: ToolDefinition",
        output: "ToolSchema",
        base: None,
        fields: &[
            Field("name", "tool.name", Always),
            Field("description", "tool.description", Always),
            Field("parameters", "tool.parameters", Always),
        ],
    },
    Shape {
        name: "sessionFlags",
        inputs: "definition: AgentDefinition, invocation: AgentInvocationOptions, format: GenerateOptions['outputFormat']",
        output: "OutputFlags",
        base: None,
        fields: &[
            Field("structuredOutput", "format?.type", Flag("json_schema")),
            Field("toolsDisabled", "definition.toolChoice", Flag("none")),
            Field("nativeTools", "definition.nativeTools", RequiredItems),
            Field("validateOutput", "invocation.validateOutput", Present),
        ],
    },
    Shape {
        name: "turnFlags",
        inputs: "options: RunTurnOptions",
        output: "ToolFlags",
        base: None,
        fields: &[
            Field("toolsDisabled", "options.toolChoice", Flag("none")),
            Field("nativeTools", "options.nativeTools", HasItems),
            Field("validateOutput", "options.validateOutput", Present),
        ],
    },
    Shape {
        name: "invocationContext",
        inputs: "definition: AgentDefinition, owner: AgentSession",
        output: "ModelInvocationContext",
        base: None,
        fields: &[
            Field("providerOptions", "definition.providerOptions", Defined),
            Field("resource", "owner.options.observationResource", Defined),
        ],
    },
];

pub(super) fn emit(m: &mut Module) {
    m.import(
        "import type",
        &["AgentMessageRecord", "SendAgentMessageResult"],
        "../../agent/team/types.ts",
    );
    m.import(
        "import type",
        &["TeamSessionPort", "TeamMemberAttachmentOptions"],
        "../../agent/team/contracts.ts",
    );
    m.import(
        "import type",
        &["ManagedAgentTeamOptions"],
        "../../agent/team/managed-types.ts",
    );
    m.import("import type", &["RunTurnOptions"], "../../agent/loop/turn/types.ts");
    m.import(
        "import type",
        &["AgentInvocationOptions"],
        "../../agent/session-contract.ts",
    );
    m.import("import type", &["AgentSession"], "../../agent/define/session.ts");
    m.import(
        "import type",
        &["SessionCallConfig"],
        "../../agent/define/session/model-config.ts",
    );
    m.import("import type", &["AgentDefinition"], "../../agent/define/definition.ts");
    m.import("import type", &["ToolDefinition"], "../../agent/tool/definition.ts");
    m.import(
        "import type",
        &["GenerateOptions", "ToolSchema", "ModelToolSchema"],
        "../../contract/index.ts",
    );
    m.import(
        "import type",
        &["ModelInvocationContext"],
        "../../observation/report.ts",
    );
    m.import("import type", &["SessionStart"], "./run-commands.ts");
    m.line("type Request = Omit<GenerateOptions, 'messages'>");
    m.line("type Trace = NonNullable<SessionStart['traceDetails']>");
    m.line("type ToolFlags = Pick<SessionStart, 'toolsDisabled' | 'nativeTools' | 'validateOutput'>");
    m.line("type OutputFlags = ToolFlags & Pick<SessionStart, 'structuredOutput'>");
    for shape in SHAPES {
        let result = if shape.output.is_empty() {
            String::new()
        } else {
            format!(": {}", shape.output)
        };
        m.line(&format!("export function {}({}){result} {{", shape.name, shape.inputs));
        m.line("  return {");
        if let Some(base) = shape.base {
            m.line(&format!("    ...{base},"));
        }
        let mut keys = std::collections::BTreeSet::new();
        for field in shape.fields {
            assert!(keys.insert(field.0), "duplicate request key {}", field.0);
            field.emit(m);
        }
        m.line("  }");
        m.line("}");
    }
}
