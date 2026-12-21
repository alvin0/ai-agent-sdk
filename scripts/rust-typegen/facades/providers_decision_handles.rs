use super::super::{
    Binding::{Type, Value},
    Body, Function, HandleMethod, Module, Parameter, Signature, applied, field, link, named,
};
use super::call_shape::{Arg, Call, Target};
use super::state_shape::{Dispatch, Entry, StateHandle, SymbolFactory};
use crate::render::{Declaration, Item, Type as Ty, literal};

pub(super) fn native(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("CredentialInput"),
            Type("RetryPolicyConfig"),
            Type("ModelInvocationContext"),
            Type("ResolvedRetryPolicy"),
        ],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("DecisionAdapter"), Type("PreparedDecisionCall")],
        "./adapter.ts",
    );
    link(module, false, &[Value("requireGlue")], "./bridge.ts");
    link(
        module,
        false,
        &[
            Type("DecisionModelInfo"),
            Type("DecisionRequest"),
            Type("DecisionResult"),
        ],
        "./types.ts",
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "ProviderOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("apiKey", named("CredentialInput"), true, false, &[]),
                field(
                    "baseUrl",
                    Ty::Union(vec![named("string"), named("URL")]),
                    true,
                    true,
                    &[]
                ),
                field("fetch", Ty::Query("fetch"), true, true, &[]),
                field(
                    "headers",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])]
                    ),
                    true,
                    true,
                    &[]
                ),
                field("safetyIdentifier", named("string"), true, true, &[]),
                field("requestTimeoutMs", named("number"), true, true, &[]),
                field("maxRequestBytes", named("number"), true, true, &[]),
                field("maxResponseBytes", named("number"), true, true, &[]),
                field("retryPolicy", named("RetryPolicyConfig"), true, true, &[]),
                field("allowInsecureHttp", named("boolean"), true, true, &[]),
            ],
        }
    );
    StateHandle {
        name: "NativeDecisionAdapter",
        base: "DecisionAdapter",
        parameters: vec![required("kind", "Kind"), required("options", "ProviderOptions")],
        initialize: "nativeCreate",
        entry: Dispatch::Checked(Entry {
            accessor: "requireGlue",
            package_selector: "packageOf",
            selector_arg: "kind",
        }),
        methods: methods(
            [
                "nativeRetry",
                "nativeList",
                "nativeResolve",
                "nativePrepare",
                "nativeEvaluate",
            ],
            false,
        ),
    }
    .emit(module);
    SymbolFactory {
        installer: "installNativeDecisionAdapter",
        constructor: "NativeDecisionAdapter",
        target: "DecisionAdapter",
        symbol: "@alvin0/ai-agent-sdk/native-decision-adapter",
        selector: "packageOf",
        kinds: ["typesafe", "openai"],
        packages: ["provider-typesafe", "provider-openai/decisions"],
        options: "ProviderOptions",
        entry: "requireGlue",
        operation: "nativePlugin",
    }
    .emit(module);
}

pub(super) fn llm(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("GenerateOptions"),
            Type("ModelAdapter"),
            Type("ModelInvocationContext"),
            Type("ResolvedRetryPolicy"),
        ],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("DecisionAdapter"), Type("PreparedDecisionCall")],
        "./adapter.ts",
    );
    link(module, false, &[Value("glue")], "./bridge.ts");
    link(
        module,
        false,
        &[Value("defineDecisionProviderPlugin"), Type("DecisionProviderPlugin")],
        "./plugin.ts",
    );
    link(
        module,
        false,
        &[
            Type("DecisionModelInfo"),
            Type("DecisionRequest"),
            Type("DecisionResult"),
        ],
        "./types.ts",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "LlmDecisionAdapterOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "adapter",
                    named("ModelAdapter"),
                    true,
                    false,
                    &["Raw, single-attempt SDK adapter. The decision runtime owns retries."]
                ),
                field(
                    "outputMode",
                    Ty::Union(vec![literal("json-schema"), literal("tool")]),
                    true,
                    true,
                    &[]
                ),
                field(
                    "evidence",
                    Ty::Union(vec![literal("none"), literal("model-generated")]),
                    true,
                    true,
                    &["Self-reported evidence is opt-in and always tagged model-generated."]
                ),
                field(
                    "generation",
                    applied(
                        "Readonly",
                        vec![applied(
                            "Pick",
                            vec![
                                named("GenerateOptions"),
                                Ty::Union(
                                    ["temperature", "topP", "maxTokens", "reasoningEffort"]
                                        .into_iter()
                                        .map(literal)
                                        .collect()
                                ),
                            ]
                        )]
                    ),
                    true,
                    true,
                    &[]
                ),
                field(
                    "maxResponseBytes",
                    named("number"),
                    true,
                    true,
                    &["Includes visible output, tool arguments, and reasoning. Default: 2 MiB."]
                ),
            ],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "LlmDecisionPluginOptions",
            docs: &[],
            generic: vec![],
            bases: vec![named("LlmDecisionAdapterOptions")],
            members: vec![
                field("id", named("string"), true, false, &[]),
                field("routes", Ty::Array(Box::new(named("string")), true), true, false, &[]),
            ],
        }
    );
    Function {
        name: "llmDecisionAdapter",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(
            vec![required("options", "LlmDecisionAdapterOptions")],
            named("DecisionAdapter"),
        ),
        body: Body::Construct("LlmDecisionAdapter"),
    }
    .emit(module);
    Call {
        name: "llmDecisionPlugin",
        docs: &[],
        signature: Signature::new(
            vec![required("options", "LlmDecisionPluginOptions")],
            named("DecisionProviderPlugin"),
        ),
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("llmPlugin"),
            Arg::Ref("options"),
            Arg::Ref("llmDecisionAdapter"),
            Arg::Ref("defineDecisionProviderPlugin"),
        ],
        returns: true,
        cast: false,
    }
    .emit(module);
    StateHandle {
        name: "LlmDecisionAdapter",
        base: "DecisionAdapter",
        parameters: vec![required("options", "LlmDecisionAdapterOptions")],
        initialize: "llmCreate",
        entry: Dispatch::Function("glue"),
        methods: methods(["llmRetry", "llmList", "llmResolve", "llmPrepare", "llmEvaluate"], true),
    }
    .emit(module);
}

fn required(name: &'static str, ty: &'static str) -> Parameter {
    Parameter::required(name, named(ty))
}

fn methods(
    [retry, list, resolve, prepare, evaluate]: [&'static str; 5],
    with_catalog_options: bool,
) -> Vec<HandleMethod> {
    let provider = || required("provider", "string");
    let model = || required("model", "string");
    let signal = || Parameter::optional("signal", named("AbortSignal"));
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    let mut resolve_params = vec![provider(), model()];
    let retry_params = if with_catalog_options {
        resolve_params.push(signal());
        vec![provider()]
    } else {
        vec![]
    };
    let method = |name, operation, params, result| HandleMethod {
        name,
        operation,
        signature: Signature::new(params, result),
    };
    let promise = |result| applied("Promise", vec![result]);
    vec![
        method(
            "providerRetryPolicy",
            retry,
            retry_params,
            Ty::Union(vec![named("ResolvedRetryPolicy"), named("undefined")]),
        ),
        method(
            "listModels",
            list,
            vec![provider(), signal()],
            promise(Ty::Array(Box::new(named("DecisionModelInfo")), true)),
        ),
        method(
            "resolveModel",
            resolve,
            resolve_params,
            promise(named("DecisionModelInfo")),
        ),
        method(
            "prepareDecisionCall",
            prepare,
            vec![provider(), model(), signal(), context()],
            promise(named("PreparedDecisionCall")),
        ),
        method(
            "evaluate",
            evaluate,
            vec![required("request", "DecisionRequest"), context()],
            promise(named("DecisionResult")),
        ),
    ]
}
