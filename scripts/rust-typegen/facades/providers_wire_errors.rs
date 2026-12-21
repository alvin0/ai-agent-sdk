use super::super::{
    Binding::{Type, Value},
    Body, Function, Module, Parameter, Signature, field, link, named,
};
use super::call_shape::{Arg, Call, Target};
use super::wire_error_shape::{HttpErrors, TextTransducer};
use crate::render::{Declaration, Item, Type as Ty, literal};

pub(super) fn chat_errors(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelError"), Value("ProviderRequestId")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("modelError"), Value("operation"), Type("WireError")],
        "./internal/json.ts",
    );
    link(module, false, &[Type("WireErrorBody")], "./wire.ts");
    Call {
        name: "isContentFilteredError",
        docs: &[],
        signature: Signature::new(vec![Parameter::required("detail", named("string"))], named("boolean")),
        target: Target::Function("operation"),
        args: vec![Arg::Text("contentFiltered"), Arg::Ref("detail")],
        cast: false,
        returns: true,
    }
    .emit(module);
    HttpErrors {
        code: "chatCompletionsErrorCode",
        retry_after: "chatCompletionsRetryAfterMs",
        request_id: "chatCompletionsRequestId",
        parse: "parseChatCompletionsErrorBody",
        http: "chatCompletionsHttpError",
        stream: "chatCompletionsStreamError",
        transport: "chatCompletionsTransportError",
        parsed_schema: parsed_error,
        failure_schema: http_failure,
        parsed_type: "ParsedChatCompletionsError",
        failure_type: "ChatCompletionsHttpFailure",
        body_type: "WireErrorBody",
    }
    .emit(module);
}

fn parsed_error(module: &mut Module) {
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ParsedChatCompletionsError",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "message",
                    Ty::Union(vec![named("string"), named("undefined")]),
                    true,
                    false,
                    &["Best human-readable message found, or `undefined` to fall back to the status."],
                ),
                field(
                    "detail",
                    named("string"),
                    true,
                    false,
                    &["Provider wording used for classification."]
                ),
            ],
        }
    );
}

fn http_failure(module: &mut Module) {
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ChatCompletionsHttpFailure",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("status", named("number"), true, false, &["Status of the response."]),
                field(
                    "body",
                    named("string"),
                    true,
                    false,
                    &["Response text, empty when it could not be read."]
                ),
                field("headers", named("Headers"), true, false, &["Response headers."]),
                field(
                    "displayName",
                    named("string"),
                    true,
                    false,
                    &["Provider name used in the fallback message."]
                ),
                field(
                    "url",
                    named("string"),
                    true,
                    true,
                    &["Request URL used to include its origin in diagnostics."]
                ),
            ],
        }
    );
}

pub(super) fn chat_think_tags(module: &mut Module) {
    link(module, false, &[Value("operation")], "./internal/json.ts");
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ThinkSegment",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "kind",
                    Ty::Union(vec![literal("reasoning"), literal("text")]),
                    true,
                    false,
                    &[]
                ),
                field("text", named("string"), true, false, &[]),
            ],
        }
    );
    Function {
        name: "createThinkSplitter",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(vec![], named("LeadingThinkSplitter")),
        body: Body::Construct("LeadingThinkSplitter"),
    }
    .emit(module);
    TextTransducer {
        class: "LeadingThinkSplitter",
        operation: "think",
        output: "ThinkSegment",
        result_field: "segments",
    }
    .emit(module);
}
