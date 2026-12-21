use super::super::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, export_string, link, named,
};
use super::call_shape::{Target, export_number, projected_packet};
use super::stream_shape::PullStream;
use crate::render::{Declaration, Item};

#[path = "../../../rust/core/src/provider_antigravity/constants.rs"]
mod constants;

pub(super) fn config(module: &mut Module) {
    module.module_docs(&["Service endpoints and protocol metadata. OAuth clients are supplied by the host."]);
    for (name, value) in [
        ("ANTIGRAVITY_BASE_URL", constants::BASE_URL),
        ("ANTIGRAVITY_AUTHORIZATION_URL", constants::AUTHORIZATION_URL),
        ("ANTIGRAVITY_TOKEN_URL", constants::TOKEN_URL),
    ] {
        export_string(module, name, value);
    }
    export_number(
        module,
        "ANTIGRAVITY_BROWSER_CALLBACK_PORT",
        constants::BROWSER_CALLBACK_PORT,
    );
    export_string(
        module,
        "ANTIGRAVITY_BROWSER_CALLBACK_PATH",
        constants::BROWSER_CALLBACK_PATH,
    );
    export_string(module, "ANTIGRAVITY_USER_AGENT", constants::USER_AGENT);
    use super::super::constants_shape::{Value, emit};
    emit(
        module,
        true,
        "ANTIGRAVITY_SCOPES",
        None,
        Value::Array(constants::SCOPES.iter().copied().map(Value::Text).collect()).freeze(),
    );
}

pub(super) fn serialize(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ProtocolRequest")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("rust")], "./rust.ts");
    declaration!(
        module,
        Alias {
            exported: false,
            name: "Part",
            docs: &[],
            generic: vec![],
            ty: applied("Record", vec![named("string"), named("unknown")]),
        }
    );
    projected_packet(
        module,
        "serializeAntigravityRequest",
        Signature::new(
            vec![Parameter::required("request", named("ProtocolRequest"))],
            named("Part"),
        ),
        Target::Runtime {
            accessor: "rust",
            method: "policy",
        },
        "antigravity.serialize",
        "request",
        &["options", "model", "maxTokens"],
    );
}

pub(super) fn translate(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ProtocolSseEvent"), Type("ProtocolStreamChunk")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("rust")], "./rust.ts");
    module.line("/** Cloud Code GenerateContent SSE, with lossless signatures for the next tool turn. */");
    PullStream {
        name: "translateAntigravityStream",
        event: "ProtocolSseEvent",
        chunk: "ProtocolStreamChunk",
        runtime: "rust",
        task: "antigravity.translate",
        effect: "nextEvent",
    }
    .emit(module);
}
