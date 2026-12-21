use super::super::{
    Binding::Value,
    Module, Parameter, Type, applied, field, link, named,
};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::{Call, Identity},
    array, callback, generic, required,
};
use crate::render::{Declaration, Expression, Item, MemberFormat, literal};

struct JsonObject;
impl Declaration for JsonObject {
    fn declaration() -> Item {
        let key_type = Type::Expression(Box::new(Expression::IndexSignature(
            "key",
            named("string"),
            named("JsonValue"),
        )));
        let mut key = field("key", key_type, true, false, &[]);
        key.format = MemberFormat::ReadonlyIndex;
        Item::Alias {
            exported: true,
            name: "JsonObject",
            docs: &["An object containing only lossless JSON values."],
            generic: vec![],
            ty: Type::Object(vec![key]),
        }
    }
}

struct JsonValue;
impl Declaration for JsonValue {
    fn declaration() -> Item {
        let Item::Alias { ty, .. } = JsonObject::declaration() else {
            unreachable!()
        };
        Item::Alias {
            exported: true,
            name: "JsonValue",
            docs: &["A value that survives a JSON round trip unchanged."],
            generic: vec![],
            ty: Type::Union(vec![
                named("string"),
                named("number"),
                named("boolean"),
                named("null"),
                array("JsonValue", true),
                ty,
            ]),
        }
    }
}

pub(super) fn json(module: &mut Module) {
    // Descriptor and prototype walks over live JS values stay in TypeScript.
    link(module, false, &[Value("isLosslessJsonValue")], "./json-check.ts");
    module.item::<JsonValue>();
    module.item::<JsonObject>();
    let mut check = Forward::new(
        "isJsonValue",
        vec![required("value", "unknown")],
        named("JsonValue"),
        Call("isLosslessJsonValue"),
        vec![Ref("value")],
    );
    check.predicate = Some("value");
    check.emit(module);
}

struct Branded;
impl Declaration for Branded {
    fn declaration() -> Item {
        let mut brand = field("BRAND", named("B"), true, false, &[]);
        brand.format = MemberFormat::ComputedReadonly;
        Item::Alias {
            exported: true,
            name: "Branded",
            docs: &["A string carrying a compile-time-only nominal tag."],
            generic: vec![generic("B", Some("string"))],
            ty: Type::Intersection(vec![named("string"), Type::Object(vec![brand])]),
        }
    }
}

pub(super) fn brand(module: &mut Module) {
    module.line("declare const BRAND: unique symbol");
    module.item::<Branded>();
    for (name, comment) in [
        (
            "MessageId",
            "Stable identity of one message across construction, history, and requests.",
        ),
        ("ToolCallId", "Correlates a model-issued tool call with its result."),
        (
            "ProviderRequestId",
            "Provider-issued request identifier, retained for diagnostics.",
        ),
        (
            "ReasoningEffortId",
            "Adapter-owned identifier for a model's selectable reasoning effort.",
        ),
    ] {
        let ty = applied("Branded", vec![literal(name)]).render(&mut module.counts, 0, 0);
        module.line(&format!("/** {comment} */"));
        module.line(&format!("export type {name} = {ty}"));
        Forward::new(
            name,
            vec![required("id", "string")],
            named(name),
            Identity,
            vec![Ref("id")],
        )
        .emit(module);
    }
}

pub(super) fn utf8(module: &mut Module) {
    link(module, false, &[Value("leafPolicy")], "../internal/rust-host/leaf.ts");
    Forward::new(
        "utf8ByteLength",
        vec![required("text", "string")],
        named("number"),
        Call("leafPolicy"),
        vec![Text("utf8Bytes"), Ref("text")],
    )
    .emit(module);
}

pub(super) fn version(module: &mut Module) {
    let manifest = include_str!("../../../../Cargo.toml");
    if let Some(version) = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = ")?.strip_prefix('"')?.strip_suffix('"'))
    {
        super::super::export_string(module, "SDK_VERSION", version);
    }
}

pub(super) fn never(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    let mut check = Forward::new(
        "assertNever",
        vec![
            required("value", "never"),
            Parameter::optional("context", named("string")),
        ],
        named("never"),
        super::forward::Target::Glue("requireRustRuntime", "assertNever"),
        vec![Ref("value"), Ref("context")],
    );
    check.comments = &["Throw for an unreachable variant of a closed union."];
    check.emit(module);
}

pub(super) fn release(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    let disposer = || callback(vec![], named("void"));
    Forward::new(
        "releaseOnce",
        vec![Parameter::required("action", disposer())],
        disposer(),
        super::forward::Target::Glue("requireRustRuntime", "releaseOnce"),
        vec![Ref("action")],
    )
    .emit(module);
}
