use super::shapes::{DefaultArgument, Parameter, Signature, SymbolDispatch, default_parameter};
use crate::{
    facades::{Binding::Value, DefaultValue, Module, link, named},
    render::{Generic, Type},
};

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("hasResourceLimits")],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    let list = || Type::Array(Box::new(named("unknown")), true);
    for (name, symbol, params) in [
        (
            "policy",
            "@alvin0/ai-agent-sdk/sandbox-node-policy",
            vec![
                Parameter::required("operation", named("string")),
                Parameter::rest("values", list()),
            ],
        ),
        (
            "sandboxGlue",
            "@alvin0/ai-agent-sdk/sandbox-node-glue",
            vec![
                Parameter::required("method", named("string")),
                default_parameter("args", list(), DefaultArgument::EmptyArray),
                Parameter::defaulted("hooks", named("object"), DefaultValue::EmptyObject),
            ],
        ),
    ] {
        SymbolDispatch {
            name,
            owner: "hasResourceLimits",
            symbol,
            error: "The sandbox-node package requires the sandbox Rust runtime",
            signature: Signature {
                generic: vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                params,
                result: named("T"),
            },
        }
        .emit(module);
    }
}
