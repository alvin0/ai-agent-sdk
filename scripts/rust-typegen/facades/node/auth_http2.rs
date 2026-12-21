use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

struct FetchInput;
impl Declaration for FetchInput {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "FetchInput",
            docs: &["Fetch argument types, derived so this package needs no DOM lib."],
            generic: vec![],
            ty: TsType::Indexed(
                Box::new(applied("Parameters", vec![TsType::Query("globalThis.fetch")])),
                Box::new(TsType::Literal("0".into())),
            ),
        }
    }
}

struct FetchInit;
impl Declaration for FetchInit {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "FetchInit",
            docs: &[],
            generic: vec![],
            ty: applied(
                "NonNullable",
                vec![TsType::Indexed(
                    Box::new(applied("Parameters", vec![TsType::Query("globalThis.fetch")])),
                    Box::new(TsType::Literal("1".into())),
                )],
            ),
        }
    }
}

struct FetchBody;
impl Declaration for FetchBody {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "FetchBody",
            docs: &[],
            generic: vec![],
            ty: applied(
                "NonNullable",
                vec![TsType::Indexed(Box::new(named("FetchInit")), Box::new(literal("body")))],
            ),
        }
    }
}

struct PreparedRequest;
impl Declaration for PreparedRequest {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "PreparedRequest",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("url", named("URL"), true, false, &[]),
                field("method", named("string"), true, false, &[]),
                field("headers", named("Headers"), true, false, &[]),
                field(
                    "bytes",
                    TsType::Union(vec![named("Uint8Array"), named("undefined")]),
                    true,
                    false,
                    &["Buffered body; replayable for redirects and refused-stream retries."],
                ),
                field(
                    "stream",
                    TsType::Union(vec![
                        applied("ReadableStream", vec![named("Uint8Array")]),
                        named("undefined"),
                    ]),
                    true,
                    false,
                    &["Streaming body; sent once and never replayed."],
                ),
                field("signal", named("AbortSignal"), true, false, &[]),
                field(
                    "signalOwner",
                    named("Request"),
                    true,
                    true,
                    &["Keep an input Request's signal owner reachable while its exchange is active."],
                ),
                field(
                    "redirect",
                    TsType::Indexed(Box::new(named("Request")), Box::new(literal("redirect"))),
                    true,
                    false,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn auth_node_http2_request(module: &mut Module) {
    module.module_docs(&["Fetch Request → HTTP/2 request headers and body."]);
    link(module, false, &[Type("OutgoingHttpHeaders")], "node:http2");
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy")],
        "../common/bridge.ts",
    );
    module.module_docs(&[]);
    crate::facades::export_string(
        module,
        "DEFAULT_ACCEPT_ENCODING",
        super::auth_defaults::DEFAULT_ACCEPT_ENCODING,
    );
    module.module_docs(&[]);
    crate::facades::export_string(module, "DEFAULT_USER_AGENT", super::auth_defaults::DEFAULT_USER_AGENT);
    module.item::<FetchInput>();
    module.item::<FetchInit>();
    module.item::<FetchBody>();
    module.item::<PreparedRequest>();
    Forward {
        name: "prepareRequest",
        comments: &[
            "Normalize through the platform `Request` so header defaults (content-type for a",
            "string or form body), method validation and signal handling match `fetch`. A",
            "`ReadableStream` body is streamed; every other body is buffered once, which gives",
            "an exact content-length and lets a refused stream or a 307/308 be replayed.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("input", named("FetchInput")),
                Parameter::required("init", TsType::Union(vec![named("FetchInit"), named("undefined")])),
            ],
            result: applied("Promise", vec![named("PreparedRequest")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Request",
            packet: Packet::Array(vec![
                Argument::Text("prepare"),
                Argument::Binding("input"),
                Argument::Binding("init"),
            ]),
            hooks: Hooks::Inline(vec![Capability::Binding("policy")]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "outgoingHeaders",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("prepared", named("PreparedRequest"))],
            result: named("OutgoingHttpHeaders"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Request",
            packet: Packet::Array(vec![Argument::Text("headers"), Argument::Binding("prepared")]),
            hooks: Hooks::Inline(vec![Capability::Binding("policy")]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}

struct BodyOptions;
impl Declaration for BodyOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "BodyOptions",
            docs: &[
                "How the body tells the transport whether it is waiting on its reader,",
                "and how long it waits on the server.",
            ],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "waiting",
                    TsType::Callback(vec![], Box::new(named("void"))),
                    true,
                    true,
                    &["The reader stopped pulling and the queue is full: do not keep the process alive for it."],
                ),
                field(
                    "reading",
                    TsType::Callback(vec![], Box::new(named("void"))),
                    true,
                    true,
                    &["The reader is pulling again."],
                ),
                field(
                    "timeoutMs",
                    named("number"),
                    true,
                    true,
                    &[
                        "Give up on a body whose server sends nothing for this long while the body is",
                        "waiting for data (as undici's `bodyTimeout`); time a full queue waits on its",
                        "reader does not count. Unset: no limit.",
                    ],
                ),
            ],
        }
    }
}

pub(super) fn auth_node_http2_response(module: &mut Module) {
    module.module_docs(&["HTTP/2 response stream → Fetch Response."]);
    link(
        module,
        false,
        &[
            Value("constants"),
            Type("ClientHttp2Stream"),
            Type("IncomingHttpHeaders"),
            Type("IncomingHttpStatusHeader"),
        ],
        "node:http2",
    );
    link(module, false, &[Value("finished"), Value("pipeline")], "node:stream");
    link(
        module,
        false,
        &[
            Value("createBrotliDecompress"),
            Value("createGunzip"),
            Value("createInflate"),
        ],
        "node:zlib",
    );
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy")],
        "../common/bridge.ts",
    );
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Binding("policy"),
            Capability::Binding("finished"),
            Capability::Binding("pipeline"),
            Capability::Member("cancelCode", "constants", "NGHTTP2_CANCEL"),
            Capability::Record(
                "decoders",
                vec![
                    Capability::Alias("gzip", "createGunzip"),
                    Capability::Alias("deflate", "createInflate"),
                    Capability::Alias("br", "createBrotliDecompress"),
                ],
            ),
        ],
    );
    Forward {
        name: "responseHeaders",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("incoming", named("IncomingHttpHeaders"))],
            result: named("Headers"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Response",
            packet: Packet::Array(vec![Argument::Text("headers"), Argument::Binding("incoming")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "cancelStream",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("stream", named("ClientHttp2Stream")),
                Parameter::required("reason", named("unknown")),
            ],
            result: named("void"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Response",
            packet: Packet::Array(vec![
                Argument::Text("cancel"),
                Argument::Binding("stream"),
                Argument::Binding("reason"),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Discard,
    }
    .emit(module);
    module.item::<BodyOptions>();
    Forward {
        name: "createResponse",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("stream", named("ClientHttp2Stream")),
                Parameter::required(
                    "incoming",
                    TsType::Intersection(vec![named("IncomingHttpHeaders"), named("IncomingHttpStatusHeader")]),
                ),
                Parameter::required(
                    "request",
                    TsType::Object(vec![
                        field("method", named("string"), true, false, &[]),
                        field("url", named("URL"), true, false, &[]),
                        field("redirected", named("boolean"), true, false, &[]),
                    ]),
                ),
                Parameter::defaulted("options", named("BodyOptions"), DefaultValue::EmptyObject),
            ],
            result: named("Response"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "http2Response",
            packet: Packet::Array(vec![
                Argument::Text("create"),
                Argument::Binding("stream"),
                Argument::Binding("incoming"),
                Argument::Binding("request"),
                Argument::Binding("options"),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
