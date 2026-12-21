use crate::render::literal;

use super::super::{DefaultValue, Module, Parameter, Type, applied, named};
use super::delegate_shape::{Delegate, DelegatedClass, Factory};

const METHODS: [&str; 5] = ["push", "close", "fail", "stop", "take"];

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[AgentSdkError]] from "../../errors/index.ts");
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");

    DelegatedClass {
        name: "RunEventBuffer",
        type_parameter: Some("T"),
        implements: None,
        comments: &["Single-consumer, non-blocking producer buffer for public run events."],
        fields: vec![],
        binding: "state",
        binding_type: applied(
            "Pick",
            vec![
                applied("RunEventBuffer", vec![named("T")]),
                Type::Union(METHODS.into_iter().map(literal).collect()),
            ],
        ),
        factory: Factory::CoreGlue("runEventBuffer", &["AgentSdkError"]),
        initializer: vec![
            Parameter::defaulted("maxEvents", named("number"), DefaultValue::Integer(100_000)),
            Parameter::defaulted("maxBytes", named("number"), DefaultValue::Integer(16 * 1024 * 1024)),
        ],
        restore: None,
        delegates: vec![
            ("push", action(vec![Parameter::required("value", named("T"))])),
            ("close", action(vec![])),
            ("fail", action(vec![Parameter::required("error", named("unknown"))])),
            ("stop", action(vec![])),
            (
                "take",
                Delegate::Method {
                    params: vec![],
                    result: Some(applied("Promise", vec![applied("IteratorResult", vec![named("T")])])),
                    returns: true,
                    comments: &[],
                    trailing_default: None,
                },
            ),
        ],
    }
    .emit(module);
}

fn action(params: Vec<Parameter>) -> Delegate {
    Delegate::Method {
        params,
        result: Some(named("void")),
        returns: false,
        comments: &[],
        trailing_default: None,
    }
}
