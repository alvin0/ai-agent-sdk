use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, Type, applied, field, link, named,
};
use super::forward::{Slot::Ref, array, required, union};
use super::handle::{BoundClass, Method, binding};
use crate::render::{Syntax, literal};

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[ImportType("BusOptions"), ImportType("QueueEntry")],
        "./bus-types.ts",
    );
    let set = || applied("Set", vec![named("string")]);
    let targets = |name| Parameter::required(name, applied("ReadonlySet", vec![named("string")]));
    let entry = || required("entry", "QueueEntry");
    let event_id = || required("eventId", "string");
    let exporter_id = || required("exporterId", "string");
    let backlog = Type::Object(vec![
        field("events", named("number"), true, false, &[]),
        field("bytes", named("number"), true, false, &[]),
    ]);
    BoundClass {
        name: "BusQueue",
        generic: vec![],
        interfaces: vec![applied("Iterable", vec![named("QueueEntry")])],
        fields: vec![],
        constructor: Some(vec![required("options", "BusOptions")]),
        readonly_param: None,
        constructor_defaults: vec![],
        binding: binding(vec![
            ("action", named("string"), false),
            ("inputs", array("unknown", false), true),
        ]),
        operation: "observationQueue",
        slots: vec![Ref("options")],
        packet: true,
        methods: vec![
            Method::getter("size", named("number")),
            Method::getter("bytes", named("number")),
            Method::new("close", vec![], named("void")),
            Method::new("iterator", vec![], applied("Iterator", vec![named("QueueEntry")]))
                .operation("iterate")
                .symbol(),
            Method::new("add", vec![entry()], named("void")),
            Method::new("delete", vec![entry()], named("boolean")),
            Method::new("settle", vec![entry(), exporter_id()], named("boolean")),
            Method::new("pending", vec![entry()], array("string", true)),
            Method::new("backlog", vec![exporter_id()], backlog),
            Method::new("holds", vec![required("fraction", "number")], named("boolean")),
            Method::new("get", vec![event_id()], union(&["QueueEntry", "undefined"])),
            Method::new(
                "admission",
                vec![required("incomingBytes", "number")],
                union(&["true", "QueueEntry", "undefined"]),
            ),
            Method::new(
                "stepIds",
                vec![required("perExporter", "number"), targets("exporterIds")],
                set(),
            ),
            Method::new("ids", vec![required("limit", "number")], set())
                .defaulted("limit", Ref("Number.POSITIVE_INFINITY")),
            Method::new(
                "checkpoint",
                vec![event_id()],
                Type::Union(vec![set(), named("undefined")]),
            ),
            Method::new(
                "select",
                vec![
                    Parameter::required("operation", Type::Union(vec![literal("batch"), literal("target")])),
                    targets("targets"),
                    Parameter::optional("exporter", named("string")),
                ],
                array("QueueEntry", false),
            ),
            Method::new(
                "targetPending",
                vec![targets("targets")],
                Type::Array(
                    Box::new(Type::Syntax(Syntax::Group(Box::new(array("string", true))))),
                    true,
                ),
            ),
        ],
    }
    .emit(module);
}
