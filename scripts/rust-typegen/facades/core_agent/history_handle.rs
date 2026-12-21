use super::super::{DefaultValue, Docs, Module, Parameter, Signature, Type, constants_shape, field, named};
use super::delegate_shape::{Delegate, DelegatedClass, Factory, Restore};

fn readonly_array(element: Type) -> Type {
    Type::Array(Box::new(element), true)
}

fn optional(ty: &'static str) -> Type {
    Type::Union(vec![named(ty), named("undefined")])
}

fn method(params: Vec<Parameter>, result: Type, comments: Docs) -> Delegate {
    let returns = !matches!(result, Type::Name("void"));
    Delegate::Method {
        params,
        result: Some(result),
        returns,
        comments,
        trailing_default: None,
    }
}

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [
        [createHistoryHost], [restoreHistoryHost], [type HistoryHost]
    ] from "../../internal/rust-host/history-host.ts");
    ts_link!(module, type_only [[Message]] from "../../message/index.ts");
    ts_link!(module, type_only [
        [ImageRetentionMetrics], [ImageRetentionOptions], [ImageRetentionSnapshot], [ResolvedImageRetentionOptions]
    ] from "./image-retention.ts");
    ts_link!(module, type_only [
        [SurfaceOp], [HistoryEntry], [HistoryEvent], [HistoryLimits], [HistorySnapshot]
    ] from "./types.ts");

    let write = Type::Object(vec![
        field("event", named("HistoryEvent"), true, false, &[]),
        field("surfaceOp", named("SurfaceOp"), true, true, &[]),
    ]);
    let limits = || Parameter::defaulted("limits", named("HistoryLimits"), DefaultValue::EmptyObject);
    DelegatedClass {
        name: "History",
        type_parameter: None,
        implements: None,
        comments: &["Append-only conversation history with a replaceable model-facing projection."],
        fields: vec![],
        binding: "host",
        binding_type: named("HistoryHost"),
        factory: Factory::FunctionWithOwner("createHistoryHost"),
        initializer: vec![limits()],
        restore: Some(Restore {
            factory: "restoreHistoryHost",
            signature: Signature::new(
                vec![
                    Parameter::required("snapshot", named("HistorySnapshot")),
                    limits(),
                    Parameter::optional("imageRetention", named("ImageRetentionOptions")),
                ],
                named("History"),
            ),
            initializer: Parameter::required("limits", named("HistoryLimits")),
        }),
        delegates: vec![
            (
                "append",
                Delegate::Method {
                    params: vec![
                        Parameter::required("event", named("HistoryEvent")),
                        Parameter::required("surfaceOp", named("SurfaceOp")),
                    ],
                    result: Some(named("HistoryEntry")),
                    returns: true,
                    comments: &[],
                    trailing_default: Some("append"),
                },
            ),
            (
                "appendBatch",
                method(
                    vec![Parameter::required("writes", readonly_array(write))],
                    readonly_array(named("HistoryEntry")),
                    &["Validate and commit related history writes atomically."],
                ),
            ),
            ("entries", method(vec![], readonly_array(named("HistoryEntry")), &[])),
            ("messages", method(vec![], readonly_array(named("Message")), &[])),
            (
                "surface",
                method(
                    vec![],
                    readonly_array(Type::Import("./project.ts", "HistorySurfaceNode", vec![])),
                    &["Current model-visible nodes with durable seq identity, in surface order."],
                ),
            ),
            ("generation", method(vec![], named("number"), &[])),
            ("snapshot", method(vec![], named("HistorySnapshot"), &[])),
            (
                "configureImageRetention",
                method(
                    vec![Parameter::required(
                        "input",
                        Type::Union(vec![
                            named("ImageRetentionOptions"),
                            named("ResolvedImageRetentionOptions"),
                        ]),
                    )],
                    named("void"),
                    &[],
                ),
            ),
            (
                "imageRetentionPolicy",
                method(vec![], optional("ResolvedImageRetentionOptions"), &[]),
            ),
            (
                "imageRetentionSnapshot",
                method(vec![], optional("ImageRetentionSnapshot"), &[]),
            ),
            (
                "recordImageRetention",
                method(
                    vec![Parameter::required("metrics", named("ImageRetentionMetrics"))],
                    named("void"),
                    &[],
                ),
            ),
        ],
    }
    .emit(module);
    constants_shape::emit(
        module,
        true,
        "canonicalHistoryEntries",
        None,
        super::delegate_shape::prototype_method("History", "entries"),
    );
    ts_link!(module, type_export [
        [SurfaceOp], [CompactionBackoffReason], [HistoryEvent], [HistoryEntry], [HistorySnapshot], [HistoryLimits]
    ] from "./types.ts");
}
