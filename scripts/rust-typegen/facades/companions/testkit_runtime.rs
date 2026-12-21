use super::runtime::SymbolBinding;
use crate::facades::{Binding::Value, Module, applied, link, named};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat, Syntax, Type};

fn arg(name: &'static str, ty: Type) -> Argument {
    Argument {
        rest: false,
        name,
        optional: false,
        ty,
    }
}

fn optional(name: &'static str, ty: Type) -> Argument {
    Argument {
        optional: true,
        ..arg(name, ty)
    }
}

fn callback(args: Vec<Argument>, result: Type) -> Type {
    Type::Callback(args, Box::new(result))
}

fn method(name: &'static str, ty: Type) -> Member {
    Member {
        name,
        ty,
        format: MemberFormat::Method,
        optional: false,
        docs: &[],
    }
}

struct Callback;
impl Declaration for Callback {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "Callback",
            docs: &[],
            generic: vec![],
            ty: callback(
                vec![arg("payload", named("unknown")), arg("signal", named("AbortSignal"))],
                named("unknown"),
            ),
        }
    }
}

struct Runtime;
impl Declaration for Runtime {
    fn declaration() -> Item {
        let signal = || optional("signal", named("AbortSignal"));
        let operation = || arg("operation", named("string"));
        let input = || arg("input", named("unknown"));
        let promise = || applied("Promise", vec![named("unknown")]);
        Item::Interface {
            exported: false,
            name: "Runtime",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                method(
                    "glue",
                    callback(
                        vec![
                            arg("method", named("string")),
                            arg("args", Type::Array(Box::new(named("unknown")), true)),
                            arg("hooks", named("object")),
                        ],
                        named("unknown"),
                    ),
                ),
                method(
                    "task",
                    callback(
                        vec![
                            operation(),
                            input(),
                            arg(
                                "callbacks",
                                applied("ReadonlyMap", vec![named("string"), named("Callback")]),
                            ),
                            signal(),
                        ],
                        promise(),
                    ),
                ),
                method(
                    "policy",
                    Type::Syntax(Syntax::GenericCallback(
                        vec![Generic {
                            name: "T",
                            constraint: None,
                            default: None,
                        }],
                        vec![
                            operation(),
                            input(),
                            optional(
                                "dispatch",
                                callback(
                                    vec![arg("kind", named("string")), arg("payload", named("unknown"))],
                                    named("unknown"),
                                ),
                            ),
                            optional(
                                "rehydrate",
                                callback(
                                    vec![arg("type", named("string")), arg("message", named("string"))],
                                    Type::Union(vec![named("Error"), named("undefined")]),
                                ),
                            ),
                        ],
                        Box::new(named("T")),
                    )),
                ),
                method(
                    "effect",
                    callback(
                        vec![operation(), arg("callback", named("Callback")), signal()],
                        promise(),
                    ),
                ),
            ],
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    module.item::<Callback>();
    module.item::<Runtime>();
    SymbolBinding {
        accessor: "requireRuntime",
        owner: "ModelAdapter",
        symbol: "@alvin0/ai-agent-sdk/observation-companions",
        ty: "Runtime",
        missing: "The testkit package requires the core Rust runtime",
        required_method: Some("glue"),
        reflect: false,
        exported: true,
    }
    .emit(module);
}
