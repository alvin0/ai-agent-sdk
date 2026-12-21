use super::super::{Module, Parameter, Signature, Type, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::Syntax;

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[usesNativeHistoryClone]] from "./journal-indexes.ts");
    ts_link!(module, type_only [[ContentValidationState]] from "./validation-primitives.ts");
    emit_forward(
        module,
        Forward {
            name: "validateMessage",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("unknown")),
                    Parameter::required("path", named("string")),
                    Parameter::required("state", named("ContentValidationState")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("historyValidation"),
                Slot::Packet(&[
                    Slot::Label("message"),
                    Slot::Value("value"),
                    Slot::Value("path"),
                    Slot::Value("state"),
                    Slot::Capture("usesNativeHistoryClone", &[]),
                ]),
            ],
            result: ResultMode::Ignore,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "validateToolExecutionResult",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("unknown")),
                    Parameter::required("path", named("string")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("historyValidation"),
                Slot::Packet(&[Slot::Label("result"), Slot::Value("value"), Slot::Value("path")]),
            ],
            result: ResultMode::Ignore,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "validateDetachedContent",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("unknown")),
                    Parameter::required("path", named("string")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("historyValidation"),
                Slot::Packet(&[Slot::Label("content"), Slot::Value("value"), Slot::Value("path")]),
            ],
            result: ResultMode::Ignore,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "simpleTextMessage",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("value", named("unknown"))],
                generic: vec![],
                result: Type::Union(vec![
                    Type::Syntax(Syntax::Tuple(
                        vec![
                            Type::Syntax(Syntax::TupleLabel("id", Box::new(named("string")))),
                            Type::Syntax(Syntax::TupleLabel("role", Box::new(named("string")))),
                        ],
                        true,
                    )),
                    named("undefined"),
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("historyValidation"),
                Slot::Packet(&[Slot::Label("simple"), Slot::Value("value")]),
            ],
            result: ResultMode::Cast(Type::Union(vec![
                Type::Syntax(Syntax::Tuple(vec![named("string"), named("string")], true)),
                named("undefined"),
            ])),
        },
    );
}
