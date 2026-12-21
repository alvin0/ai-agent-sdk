use super::super::{Binding::Value, Module, Type, field, link, named};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::{Call, Glue},
    required,
};
use crate::render::{Declaration, Item, literal};

struct Rejection;
impl Declaration for Rejection {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "ApiKeyRejection",
            docs: &["Why a supplied key cannot be used."],
            generic: vec![],
            ty: Type::Union(vec![literal("empty"), literal("illegalCharacters")]),
        }
    }
}

struct Verdict;
impl Declaration for Verdict {
    fn declaration() -> Item {
        let branch = |passed, key, ty| {
            Type::Object(vec![
                field("ok", named(passed), true, false, &[]),
                field(key, named(ty), true, false, &[]),
            ])
        };
        Item::Alias {
            exported: true,
            name: "ApiKeyCheck",
            docs: &[],
            generic: vec![],
            ty: Type::Union(vec![
                branch("true", "value", "string"),
                branch("false", "reason", "ApiKeyRejection"),
            ]),
        }
    }
}

pub(super) fn key(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "../errors/agent-sdk-error.ts");
    link(module, false, &[Value("leafPolicy")], "../internal/rust-host/leaf.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.item::<Rejection>();
    module.item::<Verdict>();
    Forward::new(
        "normalizeApiKey",
        vec![required("raw", "string")],
        named("ApiKeyCheck"),
        Call("leafPolicy"),
        vec![Text("normalizeApiKey"), Ref("raw")],
    )
    .emit(module);
    Forward::new(
        "assertUsableApiKey",
        vec![
            required("raw", "string"),
            required("provider", "string"),
            required("ref", "string"),
        ],
        named("string"),
        Glue("requireRustRuntime", "assertUsableApiKey"),
        vec![Ref("raw"), Ref("provider"), Ref("ref"), Ref("AgentSdkError")],
    )
    .emit(module);
}

struct AppIdentity;
impl Declaration for AppIdentity {
    fn declaration() -> Item {
        Item::Interface {
            name: "AppIdentity",
            exported: true,
            docs: &["Public application identity sent to providers."],
            generic: vec![],
            bases: vec![],
            members: ["product", "version", "url"]
                .into_iter()
                .map(|name| field(name, named("string"), false, false, &[]))
                .collect(),
        }
    }
}

pub(super) fn attribution(module: &mut Module) {
    use super::super::{
        applied,
        constants_shape::{self, Value as Constant},
    };
    use super::constants::{SDK_PRODUCT, SDK_URL};
    link(module, false, &[Value("SDK_VERSION")], "../primitives/version.ts");
    module.link("export", &["SDK_VERSION"], None);
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.item::<AppIdentity>();
    constants_shape::emit(
        module,
        true,
        "APP_IDENTITY",
        Some(named("AppIdentity")),
        Constant::Record(vec![
            ("product", Constant::Text(SDK_PRODUCT)),
            ("version", Constant::reference("SDK_VERSION")),
            ("url", Constant::Text(SDK_URL)),
        ]),
    );
    let target = Glue("requireRustRuntime", "httpAttribution");
    for (name, result) in [
        ("userAgent", named("string")),
        (
            "attributionHeaders",
            applied("Record", vec![named("string"), named("string")]),
        ),
    ] {
        let mut forward = Forward::new(
            name,
            vec![required("identity", "AppIdentity")],
            result,
            target,
            vec![Text(name), Ref("identity")],
        );
        forward.defaults = vec![("identity", Ref("APP_IDENTITY"))];
        forward.emit(module);
    }
}
