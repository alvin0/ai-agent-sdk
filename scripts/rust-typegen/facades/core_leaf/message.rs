use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, Type, applied, field, link, named,
};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::{Call, Glue},
    array, generic, required,
};
use crate::render::literal;

const MESSAGE_POLICY: &str = "messagePolicy";

pub(super) fn message(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value(MESSAGE_POLICY)],
        "../internal/rust-host/message.ts",
    );
    link(module, false, &[Value("systemRandomId")], "../platform/adapter.ts");
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    link(module, false, &[Value("rememberDetachedMessage")], "./detached.ts");
    crate::contracts::message::value::emit(module);

    let mut freeze = Forward::new(
        "freezeMessage",
        vec![required("message", "T")],
        named("T"),
        Glue("requireRustRuntime", "messageLeaf"),
        vec![
            Text("freeze"),
            Ref("message"),
            Ref("deepFreeze"),
            Ref("rememberDetachedMessage"),
        ],
    );
    freeze.generic = vec![generic("T", Some("Message"))];
    freeze.comments = &["Detach and deep-freeze a message whose identity already exists."];
    freeze.emit(module);

    for (name, input, message_type, user) in [
        ("createMessage", "NewMessage", "Message", false),
        ("createUserMessage", "NewUserMessage", "UserMessage", true),
        (
            "createAssistantMessage",
            "NewAssistantMessage",
            "AssistantMessage",
            true,
        ),
    ] {
        let mut forbidden = vec![field("id", named("never"), true, true, &[])];
        if user {
            forbidden.push(field("role", named("never"), true, true, &[]));
        }
        let generic_input = message_type != "AssistantMessage";
        let ty = named(if generic_input { "T" } else { input });
        let param = Parameter::required("input", Type::Intersection(vec![ty, Type::Object(forbidden)]));
        let mut properties = vec![literal("id")];
        if user {
            properties.push(literal("role"));
        }
        let result = if generic_input {
            Type::Intersection(vec![
                named("T"),
                applied("Pick", vec![named(message_type), Type::Union(properties)]),
            ])
        } else {
            named(message_type)
        };
        let mut create = constructor(name, param, result, "input");
        if generic_input {
            create.generic = vec![generic("T", Some(input))];
        }
        create.emit(module);
    }

    let [block, origin, role] = super::constants::TEXT_SHAPE;
    link(module, false, &[Value("textMessageView")], "../internal/rust-host/text-message.ts");
    Forward::new(
        "createTextMessage",
        vec![required("text", "string")],
        named("UserMessage"),
        Call("textMessageView"),
        vec![Ref("text"), Text(block), Text(origin), Text(role), Ref("systemRandomId")],
    )
    .emit(module);
    crate::contracts::message::value::emit_tool_result_input(module);
    constructor(
        "createToolResultMessage",
        required("input", "ToolResultMessageInput"),
        named("ToolResultMessage"),
        "input",
    )
    .emit(module);
}

fn constructor(name: &'static str, param: Parameter, ty: Type, value: &'static str) -> Forward {
    Forward::new(
        name,
        vec![param],
        ty,
        Call(MESSAGE_POLICY),
        vec![
            Text(name),
            Ref(value),
            Text("handle"),
            Ref("freezeMessage"),
            Ref("systemRandomId"),
        ],
    )
}

pub(super) fn projection(module: &mut Module) {
    link(
        module,
        false,
        &[
            ImportType("ContentBlock"),
            ImportType("DocumentBlock"),
            ImportType("ImageBlock"),
        ],
        "./content.ts",
    );
    link(
        module,
        false,
        &[Value("freezeMessage"), ImportType("Message")],
        "./message.ts",
    );
    link(
        module,
        false,
        &[Value(MESSAGE_POLICY)],
        "../internal/rust-host/message.ts",
    );

    for (name, operation) in [("contentHasImage", "hasImage"), ("contentHasDocument", "hasDocument")] {
        Forward::new(
            name,
            vec![Parameter::required("content", array("ContentBlock", true))],
            named("boolean"),
            Call(MESSAGE_POLICY),
            vec![Text(operation), Ref("content"), Text("value")],
        )
        .emit(module);
    }
    for (name, operation, block) in [
        ("textOnlyImageText", "imagePlaceholder", "ImageBlock"),
        ("textOnlyDocumentText", "documentPlaceholder", "DocumentBlock"),
    ] {
        Forward::new(
            name,
            vec![required("block", block)],
            named("string"),
            Call(MESSAGE_POLICY),
            vec![Text(operation), Ref("block"), Text("value")],
        )
        .emit(module);
    }
    for (name, operation) in [
        ("projectImagesForTextModel", "projectImages"),
        ("projectDocumentsForTextModel", "projectDocuments"),
    ] {
        Forward::new(
            name,
            vec![Parameter::required("messages", array("Message", true))],
            array("Message", true),
            Call(MESSAGE_POLICY),
            vec![Text(operation), Ref("messages"), Text("handle"), Ref("freezeMessage")],
        )
        .emit(module);
    }
}
