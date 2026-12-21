use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Type, applied, field, link, named,
};
use super::forward::{Slot::Ref, array, required, union};
use super::handle::{BoundClass, Method, binding};
use crate::render::literal;

pub(super) fn assembler(module: &mut Module) {
    link(module, false, &[ImportType("ContentBlock")], "../message/content.ts");
    link(
        module,
        false,
        &[
            Value("createMessage"),
            ImportType("Message"),
            ImportType("MessageSource"),
        ],
        "../message/message.ts",
    );
    link(
        module,
        false,
        &[
            ImportType("FinishReason"),
            ImportType("ReplayEnvelope"),
            ImportType("StreamChunk"),
            ImportType("TokenUsage"),
        ],
        "./chunk.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );

    let text = applied(
        "Extract",
        vec![
            named("ContentBlock"),
            Type::Object(vec![field("type", literal("text"), false, false, &[])]),
        ],
    );
    let text_entry = Type::Object(vec![
        field("index", named("number"), false, false, &[]),
        field("block", text, false, false, &[]),
        field("beforeNativeCall", named("boolean"), false, false, &[]),
    ]);
    BoundClass {
        name: "BlockAssembler",
        generic: vec![],
        constructor: None,
        readonly_param: None,
        constructor_defaults: vec![],
        binding: binding(vec![
            ("operation", named("string"), false),
            ("input", union(&["StreamChunk", "MessageSource"]), true),
        ]),
        operation: "newBlockAssembler",
        slots: vec![Ref("createMessage")],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::new("push", vec![required("chunk", "StreamChunk")], named("void")),
            Method::new("blocks", vec![], array("ContentBlock", false)),
            Method::getter("hasToolCalls", named("boolean")),
            Method::new("textBlocks", vec![], Type::Array(Box::new(text_entry), false)),
            Method::new("interruptedBlocks", vec![], array("ContentBlock", false)),
            Method::getter("usage", union(&["TokenUsage", "undefined"])),
            Method::getter("finish", named("FinishReason")),
            Method::getter("replayState", union(&["ReplayEnvelope", "undefined"])).operation("replay"),
            Method::new("message", vec![required("source", "MessageSource")], named("Message")),
        ],
    }
    .emit(module);
}

pub(super) fn text_accumulator(module: &mut Module) {
    link(
        module,
        false,
        &[Value("callSyncEffect"), Value("requireLeafBinding")],
        "../internal/rust-host/leaf.ts",
    );
    super::handle::SyncBindingClass {
        name: "TextAccumulator",
        binding: "LeafAssembler",
        parameter: required("initial", "string"),
        initialize: "append",
        default: super::forward::Slot::Text(""),
        methods: vec![
            Method::new("append", vec![required("delta", "string")], named("void")).operation("appendText"),
            Method::getter("length", named("number")).operation("textLength"),
            Method::getter("text", named("string")),
        ],
    }
    .emit(module);
}

#[path = "../../../../rust/core/src/protocol/block_codes.rs"]
mod block_codes;

struct Projection;
impl crate::render::Declaration for Projection {
    fn declaration() -> crate::render::Item {
        let query = || Box::new(Type::Query("BlockProjection"));
        crate::render::Item::Alias {
            exported: false,
            name: "Projection",
            docs: &[],
            generic: vec![],
            ty: Type::Indexed(query(), Box::new(Type::KeyOf(query()))),
        }
    }
}

pub(super) fn block_projection(module: &mut Module) {
    use super::super::{
        Parameter,
        constants_shape::{self, Value as Constant},
    };
    use super::forward::{
        Forward,
        Slot::Offset,
        Target::{Binding, Glue},
        callback, generic,
    };
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    let table = |module: &mut Module, name, entries: &[(&'static str, u8)]| {
        constants_shape::emit(
            module,
            true,
            name,
            None,
            Constant::Record(
                entries
                    .iter()
                    .map(|&(key, value)| (key, Constant::reference(value.to_string())))
                    .collect(),
            )
            .narrow(),
        );
    };
    table(
        module,
        "BlockProjection",
        &[
            ("Truncated", block_codes::TRUNCATED),
            ("Interrupted", block_codes::INTERRUPTED),
        ],
    );
    table(
        module,
        "RoundPhasePolicy",
        &[
            ("default", block_codes::DEFAULT_PHASES),
            ("allCommentary", block_codes::ALL_COMMENTARY),
            ("includeBoundary", block_codes::INCLUDE_BOUNDARY),
        ],
    );
    module.item::<Projection>();
    let mut project = Forward::new(
        "planBlockProjection",
        vec![
            Parameter::required("values", array("Value", true)),
            Parameter::required("kindOf", callback(vec![("value", named("Value"))], named("string"))),
            required("projection", "Projection"),
        ],
        union(&["Uint8Array", "undefined"]),
        Glue("requireRustRuntime", "projectBlockKinds"),
        vec![Ref("values"), Ref("kindOf"), Ref("projection")],
    );
    project.generic = vec![generic("Value", None)];
    project.emit(module);
    Forward::new(
        "roundCommentaryEnd",
        vec![
            required("length", "number"),
            required("boundary", "number"),
            required("policy", "number"),
        ],
        named("number"),
        Binding("requireRustRuntime", "roundCommentaryEnd"),
        vec![Ref("length"), Offset("boundary", 1), Ref("policy")],
    )
    .emit(module);
}

#[path = "../../../../rust/core/src/protocol/admission_codes.rs"]
mod admission_codes;

pub(super) fn admission(module: &mut Module) {
    use super::super::constants_shape::{self, Value as Constant};
    use admission_codes::{AFTER_FINISH, BYTE_LIMIT, EVENT_LIMIT, PUBLISH, SUPPRESS};
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    let codes = [
        ("Publish", PUBLISH),
        ("Suppress", SUPPRESS),
        ("EventLimit", EVENT_LIMIT),
        ("ByteLimit", BYTE_LIMIT),
        ("AfterFinish", AFTER_FINISH),
    ];
    constants_shape::emit(
        module,
        true,
        "Admission",
        None,
        Constant::Record(
            codes
                .into_iter()
                .map(|(key, value)| (key, Constant::reference(value.to_string())))
                .collect(),
        )
        .narrow(),
    );
    BoundClass {
        name: "StreamAdmission",
        generic: vec![],
        constructor: Some(vec![required("maxEvents", "number"), required("maxBytes", "number")]),
        readonly_param: None,
        constructor_defaults: vec![],
        binding: binding(vec![
            ("operation", named("string"), false),
            ("value", named("unknown"), true),
        ]),
        operation: "streamAdmission",
        slots: vec![Ref("maxEvents"), Ref("maxBytes")],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::new("check", vec![required("bytes", "number")], named("number")),
            Method::new("isClosed", vec![required("index", "unknown")], named("boolean")),
            Method::new("close", vec![required("index", "unknown")], named("void")),
            Method::new("finish", vec![], named("void")),
            Method::new("dispose", vec![], named("void")),
        ],
    }
    .emit(module);
}

pub(super) fn idle_timer(module: &mut Module) {
    use super::super::Parameter;
    use super::forward::{Slot::HostMethod, callback};
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.line(&format!(
        "export const MAX_TIMER_MS = {}",
        super::constants::MAX_TIMER_MS
    ));
    BoundClass {
        name: "IdleTimer",
        generic: vec![],
        constructor: Some(vec![
            required("timeoutMs", "number"),
            Parameter::required("onIdle", callback(vec![], named("void"))),
            Parameter::required("now", callback(vec![], named("number"))),
        ]),
        readonly_param: None,
        constructor_defaults: vec![("now", HostMethod("performance", "now"))],
        binding: binding(vec![("operation", named("string"), false)]),
        operation: "idleTimer",
        slots: vec![Ref("timeoutMs"), Ref("onIdle"), Ref("now"), Ref("this")],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: ["arm", "stop", "dispose"]
            .into_iter()
            .map(|name| Method::new(name, vec![], named("void")))
            .collect(),
    }
    .emit(module);
}
