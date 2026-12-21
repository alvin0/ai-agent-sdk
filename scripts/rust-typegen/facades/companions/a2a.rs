pub(super) mod client;
pub(super) mod executor;

use super::forward::Glue;
use crate::facades::{Binding::Value, Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named};
use crate::render::{Argument, Declaration, Item, Type as TsType};

pub(super) fn client_http_redirect(module: &mut Module) {
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("requireA2ARustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    struct A2ARedirectOptions;
    impl Declaration for A2ARedirectOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "A2ARedirectOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    field("allowRedirects", named("boolean"), true, false, &[]),
                    field("signal", named("AbortSignal"), true, false, &[]),
                    field("teardownTimeoutMs", named("number"), true, false, &[]),
                    field(
                        "validateEndpoint",
                        TsType::Callback(
                            vec![Argument {
                                rest: false,
                                name: "url",
                                optional: false,
                                ty: TsType::Union(vec![named("string"), named("URL")]),
                            }],
                            Box::new(named("URL")),
                        ),
                        true,
                        false,
                        &[],
                    ),
                ],
            }
        }
    }
    module.item::<A2ARedirectOptions>();
    emit_hooks(module, "hooks", &[Hook::Value("waitForSettlement")]);
    Glue::Method {
        accessor: "requireA2ARustRuntime",
        method: "a2aLinkJs",
    }
    .emit(
        module,
        "fetchA2AEndpoint",
        "fetchEndpoint",
        &["Apply redirect policy manually so every target is validated before contact."],
        Signature::new(
            vec![
                Parameter::required("baseFetch", TsType::Query("fetch")),
                Parameter::required(
                    "input",
                    TsType::Indexed(
                        Box::new(applied("Parameters", vec![TsType::Query("fetch")])),
                        Box::new(TsType::Literal("0".to_owned())),
                    ),
                ),
                Parameter::required("init", TsType::Union(vec![named("RequestInit"), named("undefined")])),
                Parameter::required("options", named("A2ARedirectOptions")),
            ],
            applied("Promise", vec![named("Response")]),
        ),
        "hooks",
        true,
    );
}

pub(super) fn client_content(module: &mut Module) {
    use super::forward::{Operation, ResultView};
    use crate::facades::Binding::Type;

    link(module, false, &[Type("Message"), Type("Task")], "@a2a-js/sdk");
    link(
        module,
        false,
        &[Type("LinkedAgentResult")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(module, false, &[Value("callA2A")], "../internal/rust-runtime/index.ts");
    Operation {
        entry: "callA2A",
        name: "normalizeResult",
        operation: "normalizeResult",
        comments: &[],
        signature: Signature::new(
            vec![Parameter::required(
                "result",
                TsType::Union(vec![named("Message"), named("Task")]),
            )],
            named("LinkedAgentResult"),
        ),
        view: ResultView::Frozen,
    }
    .emit(module);
}

pub(super) fn runtime(module: &mut Module) {
    use super::runtime::{RuntimeSlot, json_call};
    crate::companions::a2a::internal_rust_runtime_index::emit_0(module);
    RuntimeSlot {
        ty: "A2ARustRuntime",
        backend_ty: "Backend",
        getter: "getA2ARustRuntime",
        require: "requireA2ARustRuntime",
        missing: "@alvin0/ai-agent-sdk-a2a requires a Rust runtime",
        install_checks: &[
            "A2ASse",
            "A2AStream",
            "a2aCall",
            "callHost",
            "a2aExecute",
            "a2aExecutorJs",
            "a2aLinkJs",
        ],
        has_finalize_option: false,
        untyped_binding: true,
    }
    .emit(module);
    json_call(module, "callA2A", "requireA2ARustRuntime", "a2aCall", false);
    super::forward::string_key(module, "callA2AKey", "callA2A", "key");
}
