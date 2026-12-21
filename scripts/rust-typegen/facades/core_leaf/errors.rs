use super::super::{
    Binding::{Type as ImportType, Value},
    Module, export_frozen_strings, export_string, field, link, named,
};
use super::error_class::{ErrorFacts, ErrorFields, Value as FieldValue};
use super::forward::{
    Forward,
    Slot::{Ref, Stringify, Text},
    Target::{Call, InstanceOf},
    required,
};
use crate::render::{Declaration, Item};

#[path = "../../../../rust/core/src/leaf/error_codes.rs"]
mod codes;

pub(super) fn agent(module: &mut Module) {
    link(module, false, &[Value("leafPolicy")], "../internal/rust-host/leaf.ts");
    link(
        module,
        false,
        &[Value("errorPolicy")],
        "../internal/rust-host/errors.ts",
    );
    ErrorFields {
        name: "AgentSdkError",
        base: "Error",
        options: "ErrorOptions",
        args: vec![required("message", "string"), required("code", "string")],
        parent_args: vec![Ref("message"), Ref("options")],
        facts: None,
        fields: vec![
            ("code", "string", FieldValue::Name("code")),
            ("name", "string", FieldValue::TargetName),
        ],
    }
    .emit(module);
    for (name, code) in [
        ("CONTEXT_WINDOW_EXCEEDED_CODE", codes::CONTEXT_WINDOW_EXCEEDED),
        ("QUOTA_EXCEEDED_CODE", codes::QUOTA_EXCEEDED),
        ("EMPTY_RESPONSE_CODE", codes::EMPTY_RESPONSE),
        ("MISSING_CREDENTIAL_CODE", codes::MISSING_CREDENTIAL),
        ("INVALID_CREDENTIAL_CODE", codes::INVALID_CREDENTIAL),
    ] {
        export_string(module, name, code);
    }
    for (name, operation) in [
        ("isContextWindowExceededError", "contextOverflow"),
        ("isQuotaExceededError", "quotaExceeded"),
    ] {
        Forward::new(
            name,
            vec![required("detail", "string")],
            named("boolean"),
            Call("leafPolicy"),
            vec![Text(operation), Stringify("detail")],
        )
        .emit(module);
    }
    Forward::new(
        "errorChain",
        vec![required("value", "unknown")],
        named("string"),
        Call("errorPolicy"),
        vec![Text("errorChain"), Ref("value")],
    )
    .emit(module);
    let mut instance = Forward::new(
        "isAgentSdkError",
        vec![required("value", "unknown")],
        named("AgentSdkError"),
        InstanceOf("AgentSdkError"),
        vec![Ref("value")],
    );
    instance.predicate = Some("value");
    instance.emit(module);
}

struct ModelOptions;
impl Declaration for ModelOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ModelErrorOptions",
            docs: &["Provider facts and cause accepted by ModelError."],
            generic: vec![],
            bases: vec![named("ErrorOptions")],
            members: fact_fields(false),
        }
    }
}

struct ModelFailure;
impl Declaration for ModelFailure {
    fn declaration() -> Item {
        let mut members = vec![
            field("message", named("string"), true, false, &[]),
            field("code", named("string"), true, false, &[]),
        ];
        members.extend(fact_fields(true));
        Item::Interface {
            exported: true,
            name: "ModelFailure",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members,
        }
    }
}

fn fact_fields(readonly: bool) -> Vec<crate::render::Member> {
    [
        ("status", "number"),
        ("providerRetryAfterMs", "number"),
        ("requestId", "ProviderRequestId"),
    ]
    .into_iter()
    .map(|(name, ty)| field(name, named(ty), readonly, true, &[]))
    .collect()
}

pub(super) fn model(module: &mut Module) {
    link(module, false, &[Value("modelErrorFacts")], "../internal/rust-host/model-error.ts");
    link(
        module,
        false,
        &[ImportType("ProviderRequestId")],
        "../primitives/brand.ts",
    );
    link(module, false, &[Value("AgentSdkError")], "./agent-sdk-error.ts");
    link(module, false, &[ImportType("ModelFailure")], "./failure.ts");
    module.item::<ModelOptions>();
    ErrorFields {
        name: "ModelError",
        base: "AgentSdkError",
        options: "ModelErrorOptions",
        args: vec![required("message", "string"), required("code", "string")],
        parent_args: vec![Ref("message"), Ref("code"), Ref("options")],
        facts: Some(ErrorFacts {
            dispatcher: "modelErrorFacts",
        }),
        fields: vec![
            ("name", "string", FieldValue::String("ModelError")),
            ("failure", "ModelFailure", FieldValue::Frozen("facts")),
        ],
    }
    .emit(module);
    export_frozen_strings(module, "MODEL_ERROR_CODES", codes::MODEL);
    export_frozen_strings(module, "REGISTRY_ERROR_CODES", codes::REGISTRY);
}

pub(super) fn failure(module: &mut Module) {
    link(
        module,
        false,
        &[ImportType("ProviderRequestId")],
        "../primitives/brand.ts",
    );
    link(
        module,
        false,
        &[Value("errorPolicy")],
        "../internal/rust-host/errors.ts",
    );
    link(module, false, &[Value("AgentSdkError")], "./agent-sdk-error.ts");
    module.item::<ModelFailure>();
    let mut normalize = Forward::new(
        "normalizeModelFailure",
        vec![required("value", "unknown")],
        named("ModelFailure"),
        super::forward::Target::CallAsserted("errorPolicy"),
        vec![Text("modelFailure"), Ref("value"), Ref("AgentSdkError")],
    );
    normalize.wrap = Some("Object.freeze");
    normalize.emit(module);
}

pub(super) fn plugin(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "../errors/agent-sdk-error.ts");
    crate::contracts::plugin::provider_plugin::emit(module);
    frozen_codes(module, "PLUGIN_ERROR_CODES", codes::PLUGIN);
    ErrorFields {
        name: "PluginError",
        base: "AgentSdkError",
        options: "ErrorOptions",
        args: vec![
            required("message", "string"),
            required("code", "string"),
            required("pluginId", "string"),
        ],
        parent_args: vec![Ref("message"), Ref("code"), Ref("options")],
        facts: None,
        fields: vec![
            ("name", "string", FieldValue::String("PluginError")),
            ("pluginId", "string", FieldValue::Name("pluginId")),
        ],
    }
    .emit(module);
}

pub(super) fn report(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "../errors/agent-sdk-error.ts");
    crate::contracts::observation::report::emit(module);
    frozen_codes(module, "OBSERVATION_ERROR_CODES", codes::OBSERVATION);
    ErrorFields {
        name: "ModelCallObservationError",
        base: "AgentSdkError",
        options: "ErrorOptions",
        args: vec![required("message", "string"), required("report", "ModelCallReport")],
        parent_args: vec![
            Ref("message"),
            Ref("OBSERVATION_ERROR_CODES.AUDIT_UNAVAILABLE"),
            Ref("options"),
        ],
        facts: None,
        fields: vec![
            ("name", "string", FieldValue::String("ModelCallObservationError")),
            ("runId", "string", FieldValue::Field("report", "runId")),
            ("modelCallId", "string", FieldValue::Field("report", "modelCallId")),
            ("traceId", "TraceId", FieldValue::Field("report", "traceId")),
            ("report", "ModelCallReport", FieldValue::Name("report")),
        ],
    }
    .emit(module);
}

fn frozen_codes(module: &mut Module, name: &str, codes: &[(&'static str, &'static str)]) {
    let entries = codes.iter().map(|&(key, value)| (key, value, "")).collect::<Vec<_>>();
    export_frozen_strings(module, name, &entries);
}

struct IdentityConflict;
impl Declaration for IdentityConflict {
    fn declaration() -> Item {
        use super::super::Type;
        use crate::render::literal;
        let namespaces = [
            "provider-plugin-id",
            "provider-route",
            "observation-exporter-id",
            "tool-source-id",
            "tool-name",
            "skill-provider-id",
            "skill-id",
            "team-member-name",
        ];
        Item::Interface {
            exported: true,
            name: "CapabilityIdentityConflict",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "namespace",
                    Type::Union(namespaces.into_iter().map(literal).collect()),
                    true,
                    false,
                    &[],
                ),
                field("key", named("string"), true, false, &[]),
                field("firstIndex", named("number"), true, false, &[]),
                field("secondIndex", named("number"), true, false, &[]),
            ],
        }
    }
}

struct IdentityError;
impl Declaration for IdentityError {
    fn declaration() -> Item {
        use super::super::Type;
        Item::Alias {
            exported: true,
            name: "CapabilityIdentityError",
            docs: &[],
            generic: vec![],
            ty: Type::Intersection(vec![
                named("AgentSdkError"),
                Type::Object(vec![field(
                    "conflict",
                    named("CapabilityIdentityConflict"),
                    true,
                    false,
                    &[],
                )]),
            ]),
        }
    }
}

pub(super) fn identity(module: &mut Module) {
    use super::super::{Parameter, Type};
    use super::forward::{Target::Glue, array, generic};
    use crate::render::literal;
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("AgentSdkError")], "./agent-sdk-error.ts");
    module.item::<IdentityConflict>();
    export_string(module, "REDACTED_IDENTITY_KEY", codes::REDACTED_IDENTITY_KEY);
    module.item::<IdentityError>();
    super::weak::map(
        module,
        "conflicts",
        named("object"),
        named("CapabilityIdentityConflict"),
    );

    let namespace = || {
        Parameter::required(
            "namespace",
            Type::Indexed(
                Box::new(named("CapabilityIdentityConflict")),
                Box::new(literal("namespace")),
            ),
        )
    };
    let target = Glue("requireRustRuntime", "capabilityIdentity");
    let define = |name, operation, params, result, tail: &[&'static str]| {
        let mut slots = vec![Text(operation), Ref("conflicts"), Ref("AgentSdkError")];
        slots.extend(tail.iter().map(|value| Ref(value)));
        Forward::new(name, params, named(result), target, slots)
    };
    define(
        "capabilityIdentityConflict",
        "describe",
        vec![
            namespace(),
            required("firstIndex", "number"),
            required("secondIndex", "number"),
        ],
        "CapabilityIdentityConflict",
        &["namespace", "firstIndex", "secondIndex"],
    )
    .emit(module);
    define(
        "capabilityIdentityError",
        "error",
        vec![
            required("code", "string"),
            namespace(),
            required("firstIndex", "number"),
            required("secondIndex", "number"),
        ],
        "CapabilityIdentityError",
        &["code", "namespace", "firstIndex", "secondIndex"],
    )
    .emit(module);
    define(
        "assertCapabilityIdentityNamespace",
        "assert",
        vec![
            required("code", "string"),
            namespace(),
            Parameter::required("identities", array("string", true)),
        ],
        "void",
        &["code", "namespace", "identities"],
    )
    .emit(module);
    let mut inherit = define(
        "inheritCapabilityIdentityConflict",
        "inherit",
        vec![required("target", "T"), required("source", "unknown")],
        "T",
        &["target", "source"],
    );
    inherit.generic = vec![generic("T", Some("Error"))];
    inherit.emit(module);
    let mut is = define(
        "isCapabilityIdentityError",
        "is",
        vec![required("value", "unknown")],
        "CapabilityIdentityError",
        &["value"],
    );
    is.predicate = Some("value");
    is.emit(module);
}
