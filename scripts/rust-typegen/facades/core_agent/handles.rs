use crate::contracts::agent::accounting::ledger;
use crate::render::literal;

use super::super::{Binding, Module, Parameter, Type, applied, link, named};
use super::delegate_shape::{AssignedField, Delegate, DelegatedClass, Factory};

pub(super) fn ledger(module: &mut Module) {
    ledger::emit_request_import(module);
    link(
        module,
        false,
        &[Binding::Value("LedgerHost")],
        "../../internal/rust-host/ledger-host.ts",
    );
    ledger::emit_options(module);
    let status = || Parameter::required("status", named("OperationStatus"));
    let error = || Parameter::optional("error", named("unknown"));
    DelegatedClass {
        name: "RunLedger",
        type_parameter: None,
        implements: Some("RunAccountingPort"),
        comments: &["Canonical append-only accounting state for one agent invocation."],
        fields: vec![
            AssignedField("runId", named("string"), true),
            AssignedField(
                "traceId",
                Type::Indexed(Box::new(named("CorrelationContext")), Box::new(literal("traceId"))),
                true,
            ),
            AssignedField("modelInvocation", named("ModelInvocationContext"), true),
            AssignedField("mode", named("DeliveryMode"), true),
            AssignedField("terminalAuditFailure", named("boolean"), false),
        ],
        binding: "host",
        binding_type: named("LedgerHost"),
        factory: Factory::ClassWithOwner("LedgerHost"),
        initializer: vec![Parameter::required("options", named("RunLedgerOptions"))],
        restore: None,
        delegates: vec![
            (
                "usageStop",
                Delegate::Getter(Type::Union(vec![named("ModelCallPolicyDecision"), named("undefined")])),
            ),
            (
                "startOperation",
                method(
                    vec![
                        Parameter::required("kind", named("TrackedOperationKind")),
                        Parameter::optional("input", named("StartRunOperationInput")),
                    ],
                    "string",
                    true,
                ),
            ),
            (
                "endOperation",
                method(
                    vec![
                        Parameter::required("operationId", named("string")),
                        status(),
                        Parameter::optional("input", named("EndRunOperationInput")),
                    ],
                    "void",
                    false,
                ),
            ),
            (
                "recordModelCall",
                Delegate::Method {
                    params: vec![
                        Parameter::required("report", named("ModelCallReport")),
                        Parameter::required("request", named("GenerateOptions")),
                    ],
                    result: Some(applied("Promise", vec![named("ModelCallPolicyDecision")])),
                    returns: true,
                    comments: &[],
                    trailing_default: None,
                },
            ),
            (
                "recordError",
                method(vec![Parameter::required("error", named("unknown"))], "void", false),
            ),
            (
                "finalize",
                Delegate::Method {
                    params: vec![status(), Parameter::required("completed", named("boolean")), error()],
                    result: Some(applied("Promise", vec![named("LegacyRunReport")])),
                    returns: true,
                    comments: &[],
                    trailing_default: None,
                },
            ),
        ],
    }
    .emit(module);
    link(
        module,
        true,
        &[
            Binding::Value("summarizeModelCallUsage"),
            Binding::Value("authoritativeTokenUsage"),
            Binding::Value("budgetTokenTotal"),
            Binding::Value("getUsageTotals"),
        ],
        "./usage.ts",
    );
    ledger::emit_usage(module);
}

pub(super) fn model_input(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("connectInput"), Binding::Type("InputHost")],
        "./rust-input-host.ts",
    );
    let text = |name| Parameter::required(name, named("string"));
    DelegatedClass {
        name: "ManagedModelInput",
        type_parameter: None,
        implements: None,
        comments: &[],
        fields: vec![],
        binding: "binding",
        binding_type: applied("ReturnType", vec![Type::Query("connectInput")]),
        factory: Factory::Function("connectInput"),
        initializer: vec![Parameter::required("host", named("InputHost"))],
        restore: None,
        delegates: vec![
            (
                "outstanding",
                Delegate::Method {
                    params: vec![],
                    result: None,
                    returns: true,
                    comments: &[],
                    trailing_default: None,
                },
            ),
            ("cancel", method(vec![text("target")], "void", false)),
            (
                "whenIdle",
                Delegate::Method {
                    params: vec![text("target"), Parameter::optional("signal", named("AbortSignal"))],
                    result: None,
                    returns: true,
                    comments: &[],
                    trailing_default: None,
                },
            ),
            (
                "enqueue",
                Delegate::Method {
                    params: vec![
                        text("from"),
                        text("target"),
                        text("message"),
                        Parameter::required("interrupt", named("boolean")),
                    ],
                    result: None,
                    returns: false,
                    comments: &[],
                    trailing_default: None,
                },
            ),
        ],
    }
    .emit(module);
}

fn method(params: Vec<Parameter>, result: &'static str, returns: bool) -> Delegate {
    Delegate::Method {
        params,
        result: Some(named(result)),
        returns,
        comments: &[],
        trailing_default: None,
    }
}
