use super::super::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, field, link, named,
};
use super::call_shape::{Arg, Call, Target};
use super::checked_bridge::{BridgeAccessor, Requirement, iterator_hooks};
use crate::render::{Argument, Generic, Type as Ty};

const ENTRY: &str = "requireProviderHttpRuntime";

pub(super) fn bridge(module: &mut Module) {
    link(
        module,
        false,
        &[Type("HttpTransportRequestInput"), Type("HttpTransportSession")],
        "./session-types.ts",
    );
    link(
        module,
        false,
        &[Value("ModelAdapter"), Value("ModelError")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Value("cancelResponseBody"),
        ],
        "./http.ts",
    );
    link(
        module,
        false,
        &[
            Type("Callback"),
            Type("LogPayload"),
            Type("OpenBridge"),
            Type("ResolvingBridge"),
            Type("Runtime"),
        ],
        "./bridge-types.ts",
    );
    link(
        module,
        true,
        &[Type("Callback"), Type("LogPayload")],
        "./bridge-types.ts",
    );
    iterator_hooks(
        module,
        "hooks",
        &[
            ("ModelError", "ModelError"),
            ("cancelBody", "cancelResponseBody"),
        ],
        "asyncGenerator",
    );
    module.line("export { hooks as bridgeHooks }");
    BridgeAccessor {
        name: ENTRY,
        owner: "ModelAdapter",
        binding: "Runtime",
        symbol: "@alvin0/ai-agent-sdk/provider-http-bridge",
        runtime: "bridge",
        requirements: &[
            Requirement::Present(&["family", "policy"]),
            Requirement::Present(&["operate"]),
            Requirement::Present(&["adapter"]),
            Requirement::Function("glue"),
        ],
        missing: "The provider-http package requires the core Rust runtime",
        error_code: Some("TRANSPORT"),
    }
    .emit(module);
    call(
        module,
        "logRecord",
        "logRecord",
        Signature::new(
            vec![required("value", "LogPayload")],
            Ty::Intersection(vec![
                applied("Record", vec![named("string"), named("unknown")]),
                Ty::Object(vec![field("timestamp", named("string"), false, false, &[])]),
            ]),
        ),
        false,
    );
    call(
        module,
        "resolvingBridge",
        "resolve",
        Signature::new(
            vec![
                Parameter::required("caller", Ty::Union(vec![named("AbortSignal"), named("undefined")])),
                required("displayName", "string"),
                Parameter::required(
                    "prepare",
                    callback(
                        vec![argument("callbacks", callbacks())],
                        applied("Promise", vec![named("OpenBridge")]),
                    ),
                ),
            ],
            named("ResolvingBridge"),
        ),
        false,
    );
    let json = callback(
        vec![session_argument(), argument("body", named("unknown"))],
        Ty::Union(vec![named("T"), applied("Promise", vec![named("T")])]),
    );
    let raw = callback(vec![session_argument()], applied("AsyncIterable", vec![named("T")]));
    for (name, operation, consumer, consume, output) in [
        ("jsonBridge", "jsonTransport", "decode", json, "Promise"),
        ("rawBridge", "rawTransport", "use", raw, "AsyncGenerator"),
    ] {
        call(
            module,
            name,
            operation,
            Signature {
                generic: vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                params: vec![
                    required("input", "HttpTransportRequestInput"),
                    Parameter::required(consumer, consume),
                ],
                result: applied(output, vec![named("T")]),
            },
            true,
        );
    }
}

fn call(module: &mut Module, name: &'static str, operation: &'static str, signature: Signature, capture: bool) {
    let mut args = signature
        .params
        .iter()
        .map(|param| Arg::Ref(param.name))
        .collect::<Vec<_>>();
    let target = if capture {
        args.push(Arg::Ref("runtime"));
        Target::CapturedRuntime {
            accessor: ENTRY,
            method: "glue",
        }
    } else {
        Target::Runtime {
            accessor: ENTRY,
            method: "glue",
        }
    };
    Call {
        name,
        docs: &[],
        signature,
        target,
        args: vec![Arg::Text(operation), Arg::Array(args), Arg::Ref("hooks")],
        cast: true,
        returns: true,
    }
    .emit(module);
}

fn callback(args: Vec<Argument>, output: Ty) -> Ty {
    Ty::Callback(args, Box::new(output))
}

fn argument(name: &'static str, ty: Ty) -> Argument {
    Argument {
        name,
        ty,
        optional: false,
        rest: false,
    }
}

fn session_argument() -> Argument {
    argument("session", named("HttpTransportSession"))
}

fn callbacks() -> Ty {
    applied("Map", vec![named("string"), named("Callback")])
}

fn required(name: &'static str, ty: &'static str) -> Parameter {
    Parameter::required(name, named(ty))
}
