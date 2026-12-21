use super::super::{
    Binding::{Type, Value},
    Body, Function, Module, Parameter, Signature, export_string, field, hooks, link, named,
};
use super::family_shape::{family_runtime, symbol_dispatch};
use crate::companions::{provider_anthropic, provider_gemini};
use crate::render::{Type as Ty, literal};

#[path = "../../../rust/core/src/provider_family/constants.rs"]
pub(super) mod constants;

const CORE: &str = "@alvin0/ai-agent-sdk-core";
const CORE_PROVIDER: &str = "@alvin0/ai-agent-sdk-core/provider";
const HTTP: &str = "@alvin0/ai-agent-sdk-provider-http";

pub(super) fn anthropic_runtime(module: &mut Module) {
    family_runtime(module, "provider-anthropic", false);
}

pub(super) fn gemini_runtime(module: &mut Module) {
    family_runtime(module, "provider-gemini", true);
}

pub(super) fn antigravity_runtime(module: &mut Module) {
    family_runtime(module, "provider-antigravity", false);
}

pub(super) fn anthropic_adapter(module: &mut Module) {
    imports(module, &[Value("FieldFallbackAdapter")]);
    link(
        module,
        false,
        &[
            Value("ANTHROPIC_VERSION"),
            Value("DEFAULT_THINKING_BUDGETS"),
            Value("anthropicMessagesProtocol"),
            Type("AnthropicReasoningFormat"),
            Type("ThinkingBudgets"),
        ],
        "@alvin0/ai-agent-sdk-protocol-anthropic-messages",
    );
    export_string(module, "ANTHROPIC_BASE_URL", constants::ANTHROPIC_BASE_URL);
    module.link("export", &["ANTHROPIC_VERSION", "DEFAULT_THINKING_BUDGETS"], None);
    provider_anthropic::adapter::emit_0(module);
    hooks(
        module,
        "hooks",
        &[
            "rust",
            "ModelError",
            "anthropicMessagesProtocol",
            "DEFAULT_THINKING_BUDGETS",
            "defineModelProviderPlugin",
            "createHttpProvider",
            "endpointHeaders",
            "createRuntimeHttpProvider",
            "FieldFallbackAdapter",
        ],
    );
    symbol_dispatch(module, "provider-anthropic", None);
    factory(
        module,
        "anthropic",
        "Anthropic",
        "anthropicAdapter",
        "anthropicPlugin",
        "AnthropicAdapterOptions",
        "AnthropicProviderOptions",
        "AnthropicPluginOptions",
        "ModelAdapter",
        provider_anthropic::adapter::emit_1,
    );
}

pub(super) fn gemini_adapter(module: &mut Module) {
    plugin_imports(module);
    transport_imports(module, &[Type("HttpModelAdapter")]);
    link(
        module,
        false,
        &[Value("geminiInteractionsProtocol")],
        "@alvin0/ai-agent-sdk-protocol-gemini-interactions",
    );
    core_imports(module);
    link(module, false, &[Value("rust")], "./rust.ts");
    export_string(module, "GEMINI_BASE_URL", constants::GEMINI_BASE_URL);
    provider_gemini::adapter::emit_0(module);
    hooks(
        module,
        "hooks",
        &[
            "rust",
            "geminiInteractionsProtocol",
            "defineModelProviderPlugin",
            "createHttpProvider",
            "createRuntimeHttpProvider",
            "endpointHeaders",
        ],
    );
    symbol_dispatch(module, "provider-gemini", None);
    factory(
        module,
        "gemini",
        "Gemini",
        "geminiAdapter",
        "geminiPlugin",
        "GeminiAdapterOptions",
        "GeminiProviderOptions",
        "GeminiPluginOptions",
        "HttpModelAdapter",
        provider_gemini::adapter::emit_1,
    );
}

fn imports(module: &mut Module, extra: &[super::super::Binding]) {
    link(module, false, &[Value("rust")], "./rust.ts");
    core_imports(module);
    plugin_imports(module);
    transport_imports(module, extra);
}

fn core_imports(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("ModelAdapter"),
            Value("ModelError"),
            Type("ModelProviderPlugin"),
            Type("RetryPolicyConfig"),
        ],
        CORE,
    );
}

fn plugin_imports(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("defineModelProviderPlugin"),
            Type("ComposableModelProviderPlugin"),
            Type("CredentialInput"),
            Type("ModelTarget"),
        ],
        CORE_PROVIDER,
    );
}

fn transport_imports(module: &mut Module, extra: &[super::super::Binding]) {
    let mut transport = vec![
        Value("createHttpProvider"),
        Value("endpointHeaders"),
        Value("createRuntimeHttpProvider"),
        Type("CredentialSource"),
        Type("HeaderContext"),
        Type("ProviderCatalogModel"),
        Type("ProviderRequestLogger"),
        Type("ProviderResponseLogger"),
        Type("RequestContext"),
    ];
    transport.extend_from_slice(extra);
    link(module, false, &transport, HTTP);
}

pub(super) fn family_type(plugin: &'static str, family: &str) -> Ty {
    Ty::Intersection(vec![
        named(plugin),
        Ty::Object(vec![field("family", literal(family), true, false, &[])]),
    ])
}

fn factory(
    module: &mut Module,
    family: &str,
    display: &str,
    adapter: &'static str,
    plugin: &'static str,
    adapter_options: &'static str,
    provider_options: &'static str,
    plugin_options: &'static str,
    output: &'static str,
    plugin_schema: super::super::Emitter,
) {
    let signature = |options, result| Signature::new(vec![Parameter::required("options", options)], result);
    let dispatch = |operation| Body::Glue {
        entry: "glue",
        operation,
        hooks: "hooks",
    };
    let composable = || family_type("ComposableModelProviderPlugin", family);
    Function {
        name: adapter,
        comments: &[],
        overloads: vec![],
        signature: signature(named(adapter_options), named(output)),
        body: dispatch(adapter),
    }
    .emit(module);
    plugin_schema(module);
    module.line(&format!(
        "/** Preferred transactional plugin for installing the {display} provider. */"
    ));
    Function {
        name: plugin,
        comments: &[],
        overloads: vec![
            signature(named(provider_options), composable()),
            signature(named(plugin_options), named("ModelProviderPlugin")),
        ],
        signature: signature(
            Ty::Union(vec![named(provider_options), named(plugin_options)]),
            Ty::Union(vec![named("ModelProviderPlugin"), composable()]),
        ),
        body: dispatch(plugin),
    }
    .emit(module);
}
