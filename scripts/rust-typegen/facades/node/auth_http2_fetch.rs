use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Generic, Item, Member, MemberFormat, Type as TsType};

struct NodeHttp2FetchOptions;
impl Declaration for NodeHttp2FetchOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "NodeHttp2FetchOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "maxStreamsPerSession",
                    named("number"),
                    true,
                    true,
                    &["Most concurrent streams one session carries before another is opened (default 100)."],
                ),
                field(
                    "idleTimeoutMs",
                    named("number"),
                    true,
                    true,
                    &["Close a session after this long without an active stream (default 30 s)."],
                ),
                field(
                    "connectTimeoutMs",
                    named("number"),
                    true,
                    true,
                    &["Give up connecting a session after this long (default 10 s)."],
                ),
                field(
                    "bodyTimeoutMs",
                    named("number"),
                    true,
                    true,
                    &[
                        "Fail a response body whose server sends nothing for this long while the body",
                        "waits for data (default 5 min, as undici's `bodyTimeout`), so a stream the",
                        "server leaves open releases its slot. Time a body waits on a reader that is not",
                        "reading does not count.",
                    ],
                ),
                field(
                    "fallbackTtlMs",
                    named("number"),
                    true,
                    true,
                    &[
                        "How long an origin that does not negotiate h2 is sent straight through",
                        "`fallback` (default 5 min). A connect that failed for another reason (DNS,",
                        "refused, timed out) is remembered for at most 5 s, so one transient failure",
                        "does not move the origin off HTTP/2 for long.",
                    ],
                ),
                field(
                    "tls",
                    named("SecureClientSessionOptions"),
                    true,
                    true,
                    &["TLS options for new sessions, e.g. a private `ca`."],
                ),
                field(
                    "fallback",
                    TsType::Query("globalThis.fetch"),
                    true,
                    true,
                    &[
                        "Used for `http:` URLs, origins without h2, and connection failures (default:",
                        "global `fetch`, or the one it replaced when this transport is installed as the",
                        "global). Never used after `close()`: requests then reject.",
                    ],
                ),
            ],
        }
    }
}

struct NodeHttp2Fetch;
impl Declaration for NodeHttp2Fetch {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "NodeHttp2Fetch",
            docs: &["A `fetch` with a `close()` that closes every pooled session."],
            generic: vec![],
            ty: TsType::Intersection(vec![
                TsType::Query("globalThis.fetch"),
                TsType::Object(vec![Member {
                    name: "close",
                    ty: TsType::Callback(vec![], Box::new(applied("Promise", vec![named("void")]))),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                }]),
            ]),
        }
    }
}

pub(super) fn auth_node_http2_fetch(module: &mut Module) {
    link(module, false, &[Value("pipeline"), Value("Readable")], "node:stream");
    link(module, false, &[Type("SecureClientSessionOptions")], "node:http2");
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy"), Value("task")],
        "../common/bridge.ts",
    );
    link(
        module,
        false,
        &[
            Value("Http2ClosedError"),
            Value("Http2SessionPool"),
            Value("Http2UnsupportedError"),
        ],
        "./pool.ts",
    );
    link(
        module,
        false,
        &[Value("outgoingHeaders"), Value("prepareRequest")],
        "./request.ts",
    );
    link(
        module,
        false,
        &[Value("cancelStream"), Value("createResponse")],
        "./response.ts",
    );
    module.item::<NodeHttp2FetchOptions>();
    module.item::<NodeHttp2Fetch>();
    Forward {
        name: "createNodeHttp2Fetch",
        comments: &[
            "Create a `fetch` for provider options, e.g.",
            "`openAiPlugin({ apiKey, fetch: createNodeHttp2Fetch() })`.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("NodeHttp2FetchOptions"),
                DefaultValue::EmptyObject,
            )],
            result: named("NodeHttp2Fetch"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Fetch",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Inline(vec![
                Capability::Binding("pipeline"),
                Capability::Binding("Readable"),
                Capability::Binding("policy"),
                Capability::Binding("task"),
                Capability::Binding("Http2ClosedError"),
                Capability::Binding("Http2SessionPool"),
                Capability::Binding("Http2UnsupportedError"),
                Capability::Binding("outgoingHeaders"),
                Capability::Binding("prepareRequest"),
                Capability::Binding("cancelStream"),
                Capability::Binding("createResponse"),
            ]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}

pub(super) fn auth_node_http2_default(module: &mut Module) {
    module.module_docs(&["The transport Node provider plugins use when the caller supplies no `fetch`."]);
    link(module, false, &[Value("createNodeHttp2Fetch")], "./fetch.ts");
    link(module, false, &[Value("nodeGlue")], "../common/bridge.ts");
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Binding("createNodeHttp2Fetch"),
            Capability::Getter("environment", "process", "env"),
            Capability::Member("loadedFetch", "globalThis", "fetch"),
            Capability::EmptyRecord("state"),
        ],
    );
    Forward {
        name: "defaultNodeFetch",
        comments: &[
            "One process-wide HTTP/2 transport, like the platform's global dispatcher: every",
            "Node plugin shares its per-origin sessions, idle sessions close themselves and",
            "never hold the process open, so it needs no owner to close it.",
            "",
            "Returns `undefined` (keep the platform `fetch`) when a proxy is configured in the",
            "environment, because requests through this transport would bypass the proxy.",
            "Each request also goes through the global `fetch` while the application has",
            "replaced it (MSW, `vi.stubGlobal`, nock, fetch instrumentation, …) or installed",
            "a global dispatcher of its own (`setGlobalDispatcher` with a proxy, custom TLS,",
            "a mock, …), which this transport would otherwise bypass.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![default_parameter(
                "env",
                named("NodeJS.ProcessEnv"),
                DefaultArgument::Member("process", "env"),
            )],
            result: TsType::Union(vec![TsType::Query("globalThis.fetch"), named("undefined")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Default",
            packet: Packet::Array(vec![Argument::Binding("env")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "withDefaultNodeFetch",
        comments: &["Fill `fetch` with {@link defaultNodeFetch} unless the caller chose one."],
        signature: Signature {
            generic: vec![Generic {
                name: "Options",
                constraint: Some(TsType::Object(vec![field(
                    "fetch",
                    TsType::Query("globalThis.fetch"),
                    true,
                    true,
                    &[],
                )])),
                default: None,
            }],
            params: vec![Parameter::required("options", named("Options"))],
            result: named("Options"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2DefaultOptions",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "globalFetchReplaced",
        comments: &[
            "Whether the global `fetch` is no longer the runtime's own: replaced since this",
            "module loaded, or already replaced when it loaded (a mock or an instrumentation",
            "set up first). Requests then go through it, so mocks match and spans are kept.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                default_parameter(
                    "current",
                    named("unknown"),
                    DefaultArgument::Member("globalThis", "fetch"),
                ),
                Parameter::optional(
                    "loaded",
                    TsType::Object(vec![
                        field("fetch", named("unknown"), true, false, &[]),
                        field("builtin", named("boolean"), true, false, &[]),
                    ]),
                ),
            ],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2FetchReplaced",
            packet: Packet::Array(vec![Argument::Binding("current"), Argument::Binding("loaded")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "isBuiltinFetch",
        comments: &[
            "Whether `value` is the runtime's built-in `fetch`: Node's lazily loads undici",
            "from JavaScript source; Bun's is native. A wrapper (`Proxy`, bound function,",
            "`vi.fn`, an instrumentation's closure) has neither shape.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("value", named("unknown"))],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Builtin",
            packet: Packet::Array(vec![Argument::Binding("value")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "customGlobalDispatcher",
        comments: &[
            "Whether the platform `fetch` routes through a dispatcher the application chose:",
            "any dispatcher that is not undici's `Agent` (a `ProxyAgent`, `EnvHttpProxyAgent`,",
            "`MockAgent`, a composed dispatcher, …), or an `Agent` given routing options.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![default_parameter(
                "scope",
                named("object"),
                DefaultArgument::Binding("globalThis"),
            )],
            result: named("boolean"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Dispatcher",
            packet: Packet::Array(vec![Argument::Binding("scope")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
