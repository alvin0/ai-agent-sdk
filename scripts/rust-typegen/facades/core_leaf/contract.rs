use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Type, applied, field, link, named,
};
use super::forward::{Forward, Slot::Ref, Target::Glue, array, required};
use crate::render::{Declaration, Item, literal};

struct CallConfig;
impl Declaration for CallConfig {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CallConfig",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("provider", named("string"), false, false, &[]),
                field("model", named("string"), false, false, &[]),
                field("reasoningEffort", named("ReasoningEffortId"), false, true, &[]),
                field("temperature", named("number"), false, true, &[]),
                field("topP", named("number"), false, true, &[]),
                field("maxTokens", named("number"), false, true, &[]),
                field("stop", array("string", true), false, true, &[]),
                field("contextWindow", named("number"), false, true, &[]),
                field("inputModalities", array("ModelModality", true), false, true, &[]),
            ],
        }
    }
}

struct Defaults;
impl Declaration for Defaults {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CallConfigAdapterDefaults",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![field("maxTokens", named("true"), false, true, &[])],
        }
    }
}

pub(super) fn call_config(module: &mut Module) {
    link(
        module,
        false,
        &[ImportType("ReasoningEffortId")],
        "../primitives/brand.ts",
    );
    link(module, false, &[ImportType("ModelModality")], "./model-info.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.item::<CallConfig>();
    module.item::<Defaults>();
    Forward::new(
        "callConfigEquals",
        vec![required("a", "CallConfig"), required("b", "CallConfig")],
        named("boolean"),
        Glue("requireRustRuntime", "callConfigEquals"),
        vec![Ref("a"), Ref("b")],
    )
    .emit(module);
}

struct TextOutput;
impl Declaration for TextOutput {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "TextOutputFormat",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![field("type", literal("text"), true, false, &[])],
        }
    }
}
struct JsonOutput;
impl Declaration for JsonOutput {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "JsonSchemaOutputFormat",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("type", literal("json_schema"), true, false, &[]),
                field("name", named("string"), true, false, &[]),
                field(
                    "schema",
                    applied("Readonly", vec![named("JsonObject")]),
                    true,
                    false,
                    &[],
                ),
            ],
        }
    }
}
struct Output;
impl Declaration for Output {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "ModelOutputFormat",
            docs: &[],
            generic: vec![],
            ty: Type::Union(vec![named("TextOutputFormat"), named("JsonSchemaOutputFormat")]),
        }
    }
}

pub(super) fn output_format(module: &mut Module) {
    link(module, false, &[ImportType("JsonObject")], "../primitives/json.ts");
    module.item::<TextOutput>();
    module.item::<JsonOutput>();
    module.item::<Output>();
}

pub(super) fn retry(module: &mut Module) {
    use super::forward::{Slot::Text, callback};
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    module.line(&format!(
        "export const MAX_TIMER_DELAY_MS = {}",
        super::constants::MAX_TIMER_MS
    ));
    super::records::null_prototype_record(
        module,
        "defaults",
        Type::Object(vec![field("codes", array("string", true), false, true, &[])]),
    );
    crate::contracts::contract::retry_policy::emit(module);

    let target = Glue("requireRustRuntime", "retryPolicy");
    Forward::new(
        "resolveRetryPolicy",
        vec![
            super::super::Parameter::required("config", super::forward::union(&["RetryPolicyConfig", "undefined"])),
            required("path", "string"),
        ],
        named("ResolvedRetryPolicy"),
        target,
        vec![Text("resolve"), Ref("config"), Ref("path"), Ref("defaults")],
    )
    .emit(module);
    for (name, operation, failure) in [("backoffDelayMs", "backoff", false), ("retryDelayMs", "delay", true)] {
        let mut params = vec![required("policy", "ResolvedRetryPolicy")];
        let mut slots = vec![Text(operation), Ref("policy")];
        if failure {
            params.push(super::super::Parameter::required(
                "failure",
                Type::Object(vec![field("providerRetryAfterMs", named("number"), true, true, &[])]),
            ));
            slots.push(Ref("failure"));
        }
        params.extend([
            required("attempt", "number"),
            super::super::Parameter::required("random", callback(vec![], named("number"))),
        ]);
        slots.extend([Ref("attempt"), Ref("random")]);
        let result = if failure {
            Type::Union(vec![named("number"), literal("give-up")])
        } else {
            named("number")
        };
        let mut retry = Forward::new(name, params, result, target, slots);
        retry.defaults = vec![("random", Ref("Math.random"))];
        retry.emit(module);
    }
    Forward::new(
        "isRetryable",
        vec![
            required("policy", "ResolvedRetryPolicy"),
            required("code", "string"),
            required("attemptsSoFar", "number"),
        ],
        named("boolean"),
        target,
        vec![Text("allowed"), Ref("policy"), Ref("code"), Ref("attemptsSoFar")],
    )
    .emit(module);
}

struct PreparedCall;
impl Declaration for PreparedCall {
    fn declaration() -> Item {
        use crate::render::{Argument, MemberFormat};
        let mut stream = field(
            "stream",
            Type::Callback(
                vec![
                    Argument {
                        name: "options",
                        optional: false,
                        rest: false,
                        ty: named("GenerateOptions"),
                    },
                    Argument {
                        name: "context",
                        optional: true,
                        rest: false,
                        ty: named("ModelInvocationContext"),
                    },
                ],
                Box::new(applied("AsyncIterable", vec![named("StreamChunk")])),
            ),
            false,
            false,
            &["Dispatch through that generation without reading dynamic connection facts again."],
        );
        stream.format = MemberFormat::Method;
        Item::Interface {
            exported: true,
            name: "PreparedAdapterCall",
            docs: &["Metadata and the stream from one model generation."],
            generic: vec![],
            bases: vec![],
            members: vec![field("model", named("ResolvedModelInfo"), true, false, &[]), stream],
        }
    }
}

pub(super) fn adapter(module: &mut Module) {
    use super::super::{
        DefaultValue, Parameter, Signature,
        abstract_shape::{self, Argument, Method, MethodBody},
    };
    const INSTALLERS: &[(&str, &str)] = &[
        ("installIntegrationHost", "../internal/rust-host/integration.ts"),
        ("installCompanionTaskHost", "../internal/rust-host/companion.ts"),
        (
            "installObservationCompanionBridge",
            "../internal/rust-host/observation-companion.ts",
        ),
        ("installDecisionBridge", "../internal/rust-host/decision.ts"),
        ("installMcpServerBridge", "../internal/rust-host/mcp.ts"),
        ("installNodePackageBridge", "../internal/rust-host/node.ts"),
        ("installProviderHttpBridge", "../internal/rust-host/provider-http.ts"),
        ("installEncodedRunHistory", "../internal/rust-host/encoded-run-history.ts"),
    ];
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    for &(install, module_path) in INSTALLERS {
        link(module, false, &[Value(install)], module_path);
    }
    for (path, name) in [
        ("../stream/chunk.ts", "StreamChunk"),
        ("../observation/report.ts", "ModelInvocationContext"),
        ("./generate-options.ts", "GenerateOptions"),
        ("./retry-policy.ts", "ResolvedRetryPolicy"),
    ] {
        link(module, false, &[ImportType(name)], path);
    }
    link(
        module,
        false,
        &[
            ImportType("ModelCatalogOptions"),
            ImportType("ModelCatalogSnapshot"),
            ImportType("ModelInfo"),
            ImportType("ProviderInfo"),
            ImportType("ResolvedModelInfo"),
        ],
        "./model-info.ts",
    );
    link(module, false, &[Value("prepareAdapter")], "../internal/rust-host/run-adapter-call.ts");
    module.item::<PreparedCall>();
    let method = |name, params, result, body| Method {
        name,
        signature: Signature::new(params, result),
        comments: &[],
        body,
    };
    let bind = |operation, slots: &[&'static str]| MethodBody::Binding {
        family: "adapterDefaults",
        operation,
        args: std::iter::once(Argument::Receiver)
            .chain(slots.iter().map(|name| Argument::Name(name)))
            .collect(),
    };
    let promise = |ty| applied("Promise", vec![named(ty)]);
    let provider = || required("provider", "string");
    let model = || required("model", "string");
    let signal = |name| Parameter::optional(name, named("AbortSignal"));
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    abstract_shape::emit(
        module,
        "ModelAdapter",
        vec![
            method(
                "providerInfo",
                vec![provider()],
                named("ProviderInfo"),
                bind("provider", &["provider"]),
            ),
            method(
                "providerRetryPolicy",
                vec![required("_provider", "string")],
                super::forward::union(&["ResolvedRetryPolicy", "undefined"]),
                MethodBody::Undefined,
            ),
            method(
                "listModels",
                vec![required("_provider", "string"), signal("_signal")],
                applied("Promise", vec![array("ModelInfo", true)]),
                bind("list", &[]),
            ),
            method(
                "modelCatalog",
                vec![
                    provider(),
                    Parameter::defaulted("options", named("ModelCatalogOptions"), DefaultValue::EmptyObject),
                ],
                promise("ModelCatalogSnapshot"),
                bind("catalog", &["provider", "options"]),
            ),
            method(
                "resolveModel",
                vec![provider(), model(), signal("_signal")],
                promise("ResolvedModelInfo"),
                bind("model", &["provider", "model"]),
            ),
            method(
                "prepareCall",
                vec![provider(), model(), signal("signal"), context()],
                promise("PreparedAdapterCall"),
                MethodBody::ForwardSelf("prepareAdapter"),
            ),
            method(
                "stream",
                vec![required("options", "GenerateOptions"), context()],
                applied("AsyncIterable", vec![named("StreamChunk")]),
                MethodBody::Abstract,
            ),
        ],
    );
    for install in [
        "installProviderHttpBridge",
        "installEncodedRunHistory",
        "installDecisionBridge",
        "installObservationCompanionBridge",
        "installMcpServerBridge",
        "installNodePackageBridge",
        "installCompanionTaskHost",
        "installIntegrationHost",
    ] {
        module.line(&format!("{install}(ModelAdapter)"));
    }
}

pub(super) fn tool(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    crate::contracts::contract::tool::emit(module);
    let mut check = Forward::new(
        "isNativeToolSchema",
        vec![required("tool", "ModelToolSchema")],
        named("NativeToolSchema"),
        Glue("requireRustRuntime", "isNativeToolSchema"),
        vec![Ref("tool")],
    );
    check.predicate = Some("tool");
    check.emit(module);
    crate::contracts::contract::tool::emit_choice(module);
}
