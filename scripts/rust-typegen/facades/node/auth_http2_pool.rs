use super::{
    classes::{BindingHandle, ErrorMessage, MemberKind, NamedError, Operation},
    shapes::{Capability, Parameter, Signature, hooks},
};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, applied, field, link, named,
    },
    render::{Declaration, Item, Member, MemberFormat, Type as TsType},
};

struct PoolOptions;
impl Declaration for PoolOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "Http2PoolOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("maxStreamsPerSession", named("number"), true, false, &[]),
                field("idleTimeoutMs", named("number"), true, false, &[]),
                field("connectTimeoutMs", named("number"), true, false, &[]),
                field("connect", named("SecureClientSessionOptions"), true, true, &[]),
            ],
        }
    }
}

struct Lease;
impl Declaration for Lease {
    fn declaration() -> Item {
        let mut members = vec![field("session", named("ClientHttp2Session"), true, false, &[])];
        for (name, docs) in [
            (
                "unhold",
                &["Release the process reference while an unread body holds the stream slot."][..],
            ),
            (
                "hold",
                &["Restore the process reference while a reader waits for data."][..],
            ),
            ("release", &["Return the stream slot. Idempotent."][..]),
        ] {
            members.push(Member {
                name,
                optional: false,
                format: MemberFormat::Method,
                ty: TsType::Callback(vec![], Box::new(named("void"))),
                docs,
            });
        }
        Item::Interface {
            exported: true,
            name: "Http2Lease",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members,
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    module.module_docs(&["Per-origin HTTP/2 session pool with real stream multiplexing."]);
    link(
        module,
        false,
        &[
            Value("connect"),
            Type("ClientHttp2Session"),
            Type("SecureClientSessionOptions"),
        ],
        "node:http2",
    );
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy")],
        "../common/bridge.ts",
    );
    module.item::<PoolOptions>();
    module.item::<Lease>();
    NamedError {
        name: "Http2ClosedError",
        signature: Signature::new(vec![], named("void")),
        message: ErrorMessage::Text("HTTP/2 fetch has been closed"),
        options: None,
    }
    .emit(module);
    NamedError {
        name: "Http2UnsupportedError",
        signature: Signature::new(
            vec![
                Parameter::required("origin", named("string")),
                Parameter::optional("options", named("ErrorOptions")),
            ],
            named("void"),
        ),
        message: ErrorMessage::WithPrefix("origin", " does not negotiate HTTP/2"),
        options: Some("options"),
    }
    .emit(module);
    hooks(
        module,
        "hooks",
        &[
            Capability::Binding("connect"),
            Capability::Binding("policy"),
            Capability::Binding("Http2ClosedError"),
            Capability::Binding("Http2UnsupportedError"),
        ],
    );
    BindingHandle {
        name: "Http2SessionPool",
        field: "pool",
        constructor: Signature::new(
            vec![Parameter::required("options", named("Http2PoolOptions"))],
            named("void"),
        ),
        entry: "nodeGlue",
        operation: "http2Pool",
        hooks: "hooks",
        methods: vec![
            Operation {
                name: "acquire",
                action: "acquire",
                kind: MemberKind::Method,
                signature: Signature::new(
                    vec![
                        Parameter::required("origin", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("Http2Lease")]),
                ),
            },
            Operation {
                name: "close",
                action: "close",
                kind: MemberKind::Method,
                signature: Signature::new(vec![], applied("Promise", vec![named("void")])),
            },
        ],
    }
    .emit(module);
}
