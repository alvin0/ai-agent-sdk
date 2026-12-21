use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, Type, applied, field, link, named,
};
use super::forward::{
    Slot::{EmptyObject, Ref, Text},
    array, required,
};
use super::handle::{BoundClass, Method, binding};
use crate::render::{Declaration, Item, Syntax};

struct Options;
impl Declaration for Options {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "TestObservationExporterOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("id", named("string"), true, true, &[]),
                field(
                    "supportedBoundaries",
                    array("ObservationBoundary", true),
                    true,
                    true,
                    &[],
                ),
                field("failExports", named("number"), true, true, &[]),
                field("retryable", named("boolean"), true, true, &[]),
                field("rejectAck", named("boolean"), true, true, &[]),
            ],
        }
    }
}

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
        &[
            Value("createOperationId"),
            ImportType("ObservationBoundary"),
            ImportType("ObservationEvent"),
        ],
        "../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            ImportType("ExportAck"),
            ImportType("ObservationBatch"),
            ImportType("ObservationExporter"),
        ],
        "./types.ts",
    );
    let export = |signal| {
        Method::new(
            "export",
            vec![required("batch", "ObservationBatch"), required(signal, "AbortSignal")],
            applied("Promise", vec![named("ExportAck")]),
        )
    };
    let bind = || {
        binding(vec![
            ("operation", named("string"), false),
            ("args", array("unknown", false), true),
        ])
    };
    let base = || vec![named("ObservationExporter")];
    let id = || field("id", named("string"), true, false, &[]);
    let boundaries = |ty| field("supportedBoundaries", ty, true, false, &[]);
    let none = Type::Syntax(Syntax::Tuple(vec![Type::Literal(format!("{:?}", "none"))], true));
    BoundClass {
        name: "MemoryObservationExporter",
        generic: vec![],
        interfaces: base(),
        fields: vec![id(), boundaries(none)],
        constructor: Some(vec![required("id", "string")]),
        readonly_param: None,
        constructor_defaults: vec![("id", Text("memory"))],
        binding: bind(),
        operation: "observationExporter",
        slots: vec![Text("memory"), Ref("this"), Ref("id")],
        packet: true,
        methods: vec![
            export("_signal"),
            Method::new("events", vec![], array("ObservationEvent", true)),
            Method::new("batches", vec![], array("ObservationBatch", true)),
            Method::new("clear", vec![], named("void")),
        ],
    }
    .emit(module);
    module.item::<Options>();
    BoundClass {
        name: "TestObservationExporter",
        generic: vec![],
        interfaces: base(),
        fields: vec![
            id(),
            boundaries(array("ObservationBoundary", true)),
            field("exported", array("ObservationBatch", false), true, false, &[]),
            field("shutdownCalls", named("number"), false, false, &[]),
        ],
        constructor: Some(vec![Parameter::required(
            "options",
            named("TestObservationExporterOptions"),
        )]),
        readonly_param: None,
        constructor_defaults: vec![("options", EmptyObject)],
        binding: bind(),
        operation: "observationExporter",
        slots: vec![Text("test"), Ref("this"), Ref("options"), Ref("createOperationId")],
        packet: true,
        methods: vec![
            export("signal"),
            Method::new(
                "shutdown",
                vec![required("_signal", "AbortSignal")],
                applied("Promise", vec![named("void")]),
            ),
        ],
    }
    .emit(module);
}
