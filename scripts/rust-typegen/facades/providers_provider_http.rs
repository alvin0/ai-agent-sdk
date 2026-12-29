use super::super::Binding::{Type, Value};
use super::super::{Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Declaration, Item};
use crate::render::{Generic, Type as Ty, literal};

pub(super) fn common_json_snapshot(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "JsonObjectSnapshotLimits",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("maxObjectFields", named("number"), true, false, &[]),
                field("maxArrayItems", named("number"), true, false, &[]),
                field("maxDepth", named("number"), true, false, &[]),
                field("maxNodes", named("number"), true, false, &[]),
                field("maxKeyBytes", named("number"), true, false, &[]),
                field("maxBytes", named("number"), true, false, &[])
            ]
        }
    );
    Call {
        name: "snapshotJsonObject",
        docs: &["Clone bounded JSON data without evaluating accessors."],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("value", named("unknown")),
                Parameter::required("limits", named("JsonObjectSnapshotLimits")),
            ],
            result: applied(
                "Readonly",
                vec![applied("Record", vec![named("string"), named("unknown")])],
            ),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("snapshotJson"),
            Arg::Array(vec![Arg::Ref("value"), Arg::Ref("limits")]),
            Arg::Record(vec![]),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn configurable_runtime_provider(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("CREDENTIAL_CAPABILITY_API_VERSION")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(
        module,
        false,
        &[Value("defineWireProtocol"), Value("isDefinedProtocol")],
        "../protocol/definition.ts",
    );
    link(
        module,
        false,
        &[Value("DEFAULT_MAX_REQUEST_BYTES"), Type("HttpModelAdapter")],
        "../base/http-adapter.ts",
    );
    link(module, false, &[Value("snapshotWireBody")], "../common/wire-body.ts");
    link(module, false, &[Value("createHttpProvider")], "./http-provider.ts");
    link(module, false, &[Value("installDescriptor")], "./descriptor.ts");
    link(
        module,
        false,
        &[Value("installRuntime"), Value("snapshotConfiguration")],
        "./installed.ts",
    );
    link(
        module,
        false,
        &[Value("configuredMethods")],
        "../transport/codec-marker.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeHttpProviderOptions")],
        "./runtime-types.ts",
    );
    link(
        module,
        false,
        &[Value("mergeHeaderLayers")],
        "../transport/header-layers.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Alias("credentialVersion", "CREDENTIAL_CAPABILITY_API_VERSION"),
            Hook::Value("configuredMethods"),
            Hook::Value("installDescriptor"),
            Hook::Value("requireProviderHttpRuntime"),
            Hook::Alias(
                "installedSnapshot",
                "(options: Parameters<typeof installRuntime>[0]) => installRuntime(options, snapshotConfiguration)",
            ),
            Hook::Alias(
                "createHttpProvider",
                "(options: Parameters<typeof installRuntime>[0]) => installRuntime(options, createHttpProvider)",
            ),
            Hook::Value("defineWireProtocol"),
            Hook::Value("isDefinedProtocol"),
            Hook::Alias("plainData", "() => requireProviderHttpRuntime().plainData"),
            Hook::Value("snapshotWireBody"),
            Hook::Value("mergeHeaderLayers"),
            Hook::Alias("maxRequestBytes", "DEFAULT_MAX_REQUEST_BYTES"),
        ],
    );
    Call {
        name: "createRuntimeHttpProvider",
        docs: &["Create the versioned HTTP extension adapter without credential or network I/O."],
        signature: Signature {
            generic: vec![Generic {
                name: "Dialect",
                constraint: Some(named("object")),
                default: None,
            }],
            params: vec![Parameter::required(
                "options",
                applied("RuntimeHttpProviderOptions", vec![named("Dialect")]),
            )],
            result: named("HttpModelAdapter"),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("createRuntimeProvider"),
            Arg::Array(vec![Arg::Ref("options")]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    module.line("Object.defineProperty(createRuntimeHttpProvider, Symbol.for('@alvin0/ai-agent-sdk/copilot-http-factory-v1'), {");
    module.line("  value: Object.freeze({ runtime: requireProviderHttpRuntime, link: () => requireProviderHttpRuntime().glue('copilotHttpFactory', [createRuntimeHttpProvider], hooks) }),");
    module.line("})");
}

pub(super) fn observation_operations(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ModelInvocationContext")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("captureOperation")], "./capture.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    emit_hooks(module, "hooks", &[Hook::Value("captureOperation")]);
    Call {
        name: "observeCredentialOperation",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required(
                    "context",
                    Ty::Union(vec![named("ModelInvocationContext"), named("undefined")]),
                ),
                Parameter::required("provider", named("string")),
                Parameter::required(
                    "operation",
                    Ty::Union(vec![literal("resolve"), literal("refresh"), literal("login")]),
                ),
                Parameter::required(
                    "task",
                    Ty::Callback(vec![], Box::new(applied("Promise", vec![named("T")]))),
                ),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("observeOperation"),
            Arg::Array(vec![Arg::Array(vec![
                Arg::Ref("context"),
                Arg::Ref("provider"),
                Arg::Ref("operation"),
                Arg::Ref("undefined"),
                Arg::Ref("task"),
            ])]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    Call {
        name: "observeModelCatalogOperation",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required(
                    "context",
                    Ty::Union(vec![named("ModelInvocationContext"), named("undefined")]),
                ),
                Parameter::required("provider", named("string")),
                Parameter::required("origin", named("string")),
                Parameter::required(
                    "task",
                    Ty::Callback(vec![], Box::new(applied("Promise", vec![named("T")]))),
                ),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("observeOperation"),
            Arg::Array(vec![Arg::Array(vec![
                Arg::Ref("context"),
                Arg::Ref("provider"),
                Arg::Text("discover"),
                Arg::Ref("origin"),
                Arg::Ref("task"),
            ])]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn stream_types(module: &mut Module) {
    link(
        module,
        false,
        &[Type("StreamChunk"), Type("UsageCounters")],
        "@alvin0/ai-agent-sdk-core",
    );
    declaration!(
        module,
        Alias {
            exported: true,
            name: "ProviderProtocolChunk",
            docs: &["Protocol output before untrusted usage crosses the transport validator."],
            generic: vec![],
            ty: Ty::Union(vec![
                applied(
                    "Exclude",
                    vec![
                        named("StreamChunk"),
                        Ty::Object(vec![field("type", literal("usage"), true, false, &[])])
                    ]
                ),
                Ty::Object(vec![
                    field("type", literal("usage"), true, false, &[]),
                    field("usage", named("UsageCounters"), true, false, &[])
                ])
            ])
        }
    );
}
