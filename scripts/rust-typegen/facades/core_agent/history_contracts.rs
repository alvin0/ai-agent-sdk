use crate::contracts::agent::{history::image_retention_storage, trace::types};
use crate::render::Argument;

use super::super::{Binding::Value, Body, Function, Module, Parameter, Signature, Type, field, link, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};

fn readonly_array(element: &'static str) -> Type {
    Type::Array(Box::new(named(element)), true)
}

pub(super) fn trace(module: &mut Module) {
    link(
        module,
        false,
        &[Value("projectTraceTree")],
        "../../internal/rust-host/agent-trace.ts",
    );
    types::emit_id_imports(module);
    types::emit_usage_imports(module);
    module.link("export", &["createSpanId", "createTraceId", "traceparent"], None);
    types::emit_types(module);
    emit_forward(
        module,
        Forward {
            name: "buildTraceTree",
            docs: &["Project span lifecycle events into the nested shape expected by call-graph UIs."],
            signature: Signature::new(
                vec![Parameter::required("events", readonly_array("TraceEvent"))],
                readonly_array("AgentProcessSpan"),
            ),
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("projectTraceTree"),
            arguments: &[Slot::Value("events")],
            result: ResultMode::Return,
            construct: false,
        },
    );
}

pub(super) fn image_storage(module: &mut Module) {
    image_retention_storage::emit_history_imports(module);
    link(
        module,
        false,
        &[Value("historyImages")],
        "../../internal/rust-host/history-images.ts",
    );
    image_retention_storage::emit_retention_imports(module);
    let policy = || Parameter::required("policy", named("ResolvedImageRetentionOptions"));
    let number = |name| Parameter::required(name, named("number"));
    let readonly = |name, ty| field(name, ty, true, false, &[]);
    let mutable = |name, ty| field(name, ty, false, false, &[]);
    let metrics = || named("ImageRetentionMetrics");

    operation(
        module,
        "preRetentionLimits",
        "preLimits",
        vec![Parameter::required("limits", named("ResolvedHistoryLimits"))],
        named("ResolvedHistoryLimits"),
    );
    operation(
        module,
        "pruneSnapshotImages",
        "pruneSnapshot",
        vec![
            Parameter::required("entries", Type::Array(Box::new(named("HistoryEntry")), false)),
            policy(),
        ],
        Type::Object(vec![
            readonly("persistedMetrics", metrics()),
            readonly("imageCounts", readonly_array("number")),
        ]),
    );
    let callback = Type::Callback(
        vec![
            Argument {
                name: "index",
                optional: false,
                rest: false,
                ty: named("number"),
            },
            Argument {
                name: "event",
                optional: true,
                rest: false,
                ty: named("HistoryEvent"),
            },
            Argument {
                name: "removed",
                optional: true,
                rest: false,
                ty: named("number"),
            },
        ],
        Box::new(named("HistoryEvent")),
    );
    emit_forward(
        module,
        Forward {
            name: "pruneEvents",
            docs: &[],
            signature: Signature::new(
                vec![
                    Parameter::required("counts", readonly_array("number")),
                    number("limit"),
                    Parameter::required("keepLatest", named("boolean")),
                    policy(),
                    Parameter::required("payload", callback),
                ],
                Type::Intersection(vec![
                    metrics(),
                    Type::Object(vec![readonly("byteDelta", named("number"))]),
                ]),
            ),
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("historyImages"),
            arguments: &[
                Slot::Label("pruneEvents"),
                Slot::Value("counts"),
                Slot::Value("policy"),
                Slot::Value("limit"),
                Slot::Value("keepLatest"),
                Slot::Value("payload"),
            ],
            result: ResultMode::Return,
            construct: false,
        },
    );

    image_retention_storage::emit_types(module);
    operation(
        module,
        "allocateHistoryImageOverflow",
        "allocate",
        vec![number("retained"), number("added"), number("keepLatest")],
        Type::Object(vec![
            mutable("oldPrune", named("number")),
            mutable("newPrune", named("number")),
        ]),
    );
}

fn operation(module: &mut Module, name: &'static str, operation: &'static str, params: Vec<Parameter>, result: Type) {
    Function {
        name,
        comments: &[],
        overloads: vec![],
        signature: Signature::new(params, result),
        body: Body::DirectOperation {
            entry: "historyImages",
            operation,
        },
    }
    .emit(module);
}
