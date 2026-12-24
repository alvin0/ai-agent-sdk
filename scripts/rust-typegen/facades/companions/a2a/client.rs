use super::super::handles::{self, PacketClass, PacketKind, PacketMethod, PacketTag};
use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, field, hooks, link, named,
};
use crate::render::{Member, MemberFormat, Type as TsType};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    module.module_docs(&["Official A2A protocol client and AgentTeam linking helpers."]);
    super::super::projection::individual_type_import(module, &["AgentCard", "SendMessageRequest"], "@a2a-js/sdk");
    link(
        module,
        false,
        &[Value("DefaultAgentCardResolver"), Type("Client")],
        "@a2a-js/sdk/client",
    );
    link(module, false, &[Value("detachedFrozen")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[
            Type("LinkedAgentResult"),
            Type("LinkedAgentSendInput"),
            Type("LinkedAgentTransport"),
        ],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(
        module,
        false,
        &[
            Value("runA2AEffect"),
            Value("sendUnary"),
            Value("captureLinkInput"),
            Value("prepareUnary"),
            Value("prepareStream"),
        ],
        "./client/io.ts",
    );
    link(
        module,
        false,
        &[Value("requireA2ARustRuntime")],
        "./internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("defaultLimit"), Value("positiveInteger")],
        "./common/limits.ts",
    );
    link(module, false, &[Value("createA2AScope")], "./common/deadline.ts");
    link(
        module,
        false,
        &[Value("a2aErrorCode"), Value("beginA2AIntegrationOperation")],
        "./common/integration-operation.ts",
    );
    link(module, false, &[Value("sendStreaming")], "./client/stream.ts");
    link(module, false, &[Value("normalizeResult")], "./client/content.ts");
    link(
        module,
        false,
        &[Value("nonEmpty"), Value("byteLength")],
        "./client/values.ts",
    );
    link(
        module,
        false,
        &[
            Value("validateAgentCard"),
            Value("snapshotLinkOptions"),
            Value("validateEndpoint"),
            Value("endpointFetch"),
        ],
        "./client/endpoints.ts",
    );
    link(
        module,
        false,
        &[Value("defaultFactory"), Value("unlinkReport")],
        "./client/link-helpers.ts",
    );
    link(
        module,
        false,
        &[
            Type("A2AAgentLinkOptions"),
            Type("A2ALinkableTeam"),
            Type("A2AUnlinkReport"),
            Type("LinkA2AAgentOptions"),
        ],
        "./client/types.ts",
    );
    link(
        module,
        true,
        &[
            Type("A2AAgentLinkOptions"),
            Type("A2ALinkableTeam"),
            Type("A2AUnlinkReport"),
            Type("LinkA2AAgentOptions"),
        ],
        "./client/types.ts",
    );
    PacketClass {
        name: "A2AAgentLink",
        contract: "LinkedAgentTransport",
        comments: &["A resolved official SDK client presented as an AgentTeam transport."],
        entry: "bridge",
        packet: PacketKind::Prepared("instances"),
        tags: &[PacketTag::Text("protocol", "a2a/1.0", false)],
        fields: vec![
            field("agentId", named("string"), true, false, &[]),
            field("client", named("Client"), true, false, &[]),
            field(
                "agentCard",
                TsType::Union(vec![named("AgentCard"), named("undefined")]),
                true,
                false,
                &[],
            ),
            Member {
                name: "options",
                optional: false,
                format: MemberFormat::PrivateReadonly,
                ty: named("A2AAgentLinkOptions"),
                docs: &[],
            },
        ],
        constructor: handles::constructor(vec![
            Parameter::required("client", named("Client")),
            Parameter::required("options", named("A2AAgentLinkOptions")),
            Parameter::optional("agentCard", named("AgentCard")),
        ]),
        methods: vec![PacketMethod {
            overloads: vec![],
            getter: false,
            name: "send",
            operation: "send",
            comments: &[],
            signature: Signature::new(
                vec![Parameter::required("input", named("LinkedAgentSendInput"))],
                applied("Promise", vec![named("LinkedAgentResult")]),
            ),
        }],
    }
    .emit(module);
    module.line("const instances = new WeakMap<A2AAgentLink, A2AAgentLink['send']>()");
    hooks(
        module,
        "hooks",
        &[
            "instances",
            "A2AAgentLink",
            "DefaultAgentCardResolver",
            "detachedFrozen",
            "runA2AEffect",
            "sendUnary",
            "captureLinkInput",
            "prepareUnary",
            "prepareStream",
            "defaultLimit",
            "positiveInteger",
            "createA2AScope",
            "a2aErrorCode",
            "beginA2AIntegrationOperation",
            "sendStreaming",
            "normalizeResult",
            "nonEmpty",
            "byteLength",
            "validateAgentCard",
            "snapshotLinkOptions",
            "validateEndpoint",
            "endpointFetch",
            "defaultFactory",
            "unlinkReport",
        ],
    );
    handles::bridge(module, "bridge", "requireA2ARustRuntime", "a2aLinkJs", "hooks");
    module.line("function linkPromise<T>(operation: string, args: unknown[]): Promise<T> {");
    module.line("  try { return bridge<Promise<T>>(operation, args) }");
    module.line("  catch (error) { return Promise.reject(error) }");
    module.line("}");
    module.line("");
    handles::function(
        module,
        "createA2AAgentLink",
        &["Discover an Agent Card and construct a protocol link with official transports."],
        Signature::new(
            vec![Parameter::required("options", named("A2AAgentLinkOptions"))],
            applied("Promise", vec![named("A2AAgentLink")]),
        ),
        "linkPromise",
        "create",
    );
    handles::function(
        module,
        "linkA2AAgent",
        &["Discover and add a remote A2A peer to the same roster local agents use."],
        Signature::new(
            vec![
                Parameter::required("team", named("A2ALinkableTeam")),
                Parameter::required("options", named("LinkA2AAgentOptions")),
            ],
            applied(
                "Promise",
                vec![TsType::Object(vec![
                    field("link", named("A2AAgentLink"), true, false, &[]),
                    field(
                        "unlink",
                        TsType::Callback(vec![], Box::new(named("void"))),
                        true,
                        false,
                        &[],
                    ),
                    field(
                        "unlinkWithReport",
                        TsType::Callback(vec![], Box::new(named("A2AUnlinkReport"))),
                        true,
                        false,
                        &[],
                    ),
                ])],
            ),
        ),
        "linkPromise",
        "link",
    );
    link(
        module,
        true,
        &[
            Value("ClientFactory"),
            Value("DefaultAgentCardResolver"),
            Value("JsonRpcTransportFactory"),
            Value("RestTransportFactory"),
            Type("Client"),
            Type("RequestOptions"),
        ],
        "@a2a-js/sdk/client",
    );
    link(
        module,
        true,
        &[
            Type("AgentCard"),
            Type("Message"),
            Type("Part"),
            Type("StreamResponse"),
            Type("Task"),
        ],
        "@a2a-js/sdk",
    );
    module.link("export type", &["SendMessageRequest"], None);
}
