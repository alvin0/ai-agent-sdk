use super::super::forward::Glue;
use crate::facades::{Binding::Value, Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named};
use crate::render::{Argument, Generic, Type as TsType};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(module, false, &[Value("runMcpTask")], "../internal/effects.ts");
    link(
        module,
        false,
        &[Value("requireMcpRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("timeoutMilliseconds")], "./runtime-helpers.ts");
    super::super::errors::message_error(module, "McpOperationTimeoutError", None);
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("McpOperationTimeoutError"),
            Hook::Value("runMcpTask"),
            Hook::Value("timeoutMilliseconds"),
        ],
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "createAbortTimeoutScope",
        "operationScope",
        &[],
        Signature::new(
            vec![
                Parameter::required("timeoutMs", named("number")),
                Parameter::required("message", named("string")),
                Parameter::optional("callerSignal", named("AbortSignal")),
            ],
            TsType::Object(vec![
                field("signal", named("AbortSignal"), true, false, &[]),
                field(
                    "dispose",
                    TsType::Callback(vec![], Box::new(named("void"))),
                    true,
                    false,
                    &[],
                ),
            ]),
        ),
        "hooks",
        false,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "withAbortTimeout",
        "operationDeadline",
        &[],
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required(
                    "operation",
                    TsType::Callback(
                        vec![Argument {
                            rest: false,
                            name: "signal",
                            optional: false,
                            ty: named("AbortSignal"),
                        }],
                        Box::new(applied("Promise", vec![named("T")])),
                    ),
                ),
                Parameter::required("timeoutMs", named("number")),
                Parameter::required("message", named("string")),
                Parameter::optional("callerSignal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        "hooks",
        true,
    );
    Glue::Method {
        accessor: "requireMcpRuntime",
        method: "mcpJsBridge",
    }
    .emit(
        module,
        "raceAbort",
        "operationRace",
        &[],
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("promise", applied("Promise", vec![named("T")])),
                Parameter::required("signal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        "hooks",
        false,
    );
}
