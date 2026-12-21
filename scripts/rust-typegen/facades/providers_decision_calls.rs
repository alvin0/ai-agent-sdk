use super::super::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, applied, field, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::companions::decision_adapter;
use crate::render::{Generic, Type as Ty};

const PROVIDER: &str = "@alvin0/ai-agent-sdk-core/provider";

pub(super) fn http_dispatch(module: &mut Module) {
    link(module, false, &[Type("UsageCounters")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("ModelInvocationContext"), Type("SdkLogger")],
        PROVIDER,
    );
    link(module, false, &[Type("DecisionResult")], "./types.ts");
    link(module, false, &[Value("glue")], "./bridge.ts");
    decision_adapter::http_dispatch::emit_0(module);
    dispatch(
        module,
        "dispatchDecisionHttp",
        "http",
        &[],
        vec![
            Parameter::required("host", named("DecisionHttpHost")),
            Parameter::required("request", named("DecisionHttpRequest")),
        ],
        applied(
            "Promise",
            vec![Ty::Object(vec![
                field("value", named("unknown"), false, false, &[]),
                field("requestId", named("string"), false, true, &[]),
            ])],
        ),
        vec![],
    );
}

pub(super) fn workflows(module: &mut Module) {
    link(module, false, &[Type("ModelInvocationContext")], PROVIDER);
    link(module, false, &[Value("glue")], "./bridge.ts");
    link(
        module,
        false,
        &[
            Type("DecisionDescription"),
            Type("DecisionInput"),
            Type("DecisionModelHandle"),
            Type("DecisionQuestions"),
            Type("DecisionResult"),
        ],
        "./types.ts",
    );
    decision_adapter::workflows::emit_0(module);
    dispatch(
        module,
        "evaluateDecisionBatch",
        "batch",
        &["Independent states: ordered partial results; batch cancellation/deadline rejects the whole operation."],
        vec![
            Parameter::required("model", named("DecisionModelHandle")),
            Parameter::required(
                "inputs",
                Ty::Array(Box::new(applied("DecisionInput", vec![named("Q")])), true),
            ),
            Parameter::defaulted("options", named("DecisionBatchOptions"), DefaultValue::EmptyObject),
        ],
        applied(
            "Promise",
            vec![Ty::Array(
                Box::new(applied("DecisionBatchItem", vec![named("Q")])),
                true,
            )],
        ),
        vec![questions("Q")],
    );
    decision_adapter::workflows::emit_1(module);
    dispatch(
        module,
        "createDecisionTask",
        "workflow",
        &["Bind a reusable rubric to any model handle; keep model selection and credentials in setup code."],
        vec![
            Parameter::required("model", named("DecisionModelHandle")),
            Parameter::required("options", applied("DecisionTaskOptions", vec![named("Q")])),
        ],
        applied("DecisionTask", vec![named("Q")]),
        vec![questions("const Q")],
    );
}

fn questions(name: &'static str) -> Generic {
    Generic {
        name,
        constraint: Some(named("DecisionQuestions")),
        default: None,
    }
}

fn dispatch(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    docs: super::super::Docs,
    params: Vec<Parameter>,
    result: Ty,
    generic: Vec<Generic>,
) {
    let args = std::iter::once(Arg::Text(operation))
        .chain(params.iter().map(|p| Arg::Ref(p.name)))
        .collect();
    Call {
        name,
        docs,
        signature: Signature {
            generic,
            params,
            result,
        },
        target: Target::Function("glue"),
        args,
        cast: false,
        returns: true,
    }
    .emit(module);
}
