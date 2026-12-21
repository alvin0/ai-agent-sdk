use crate::facades::{Module, named};
use crate::render::{Item, Type as TsType, literal};

use super::array;

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    use crate::render::{Argument, Declaration, Member, MemberFormat};

    struct BindingContract;
    impl Declaration for BindingContract {
        fn declaration() -> Item {
            let arg = |name, ty| Argument {
                rest: false,
                name,
                optional: false,
                ty,
            };
            let method = |name, args, result| Member {
                name,
                optional: false,
                format: MemberFormat::Method,
                ty: TsType::Callback(args, Box::new(named(result))),
                docs: &[],
            };
            Item::Interface {
                exported: true,
                name: "SandboxRustRuntime",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    method(
                        "sandboxCall",
                        vec![
                            arg("operation", named("string")),
                            arg("input", named("string")),
                            arg(
                                "compare",
                                TsType::Callback(vec![arg("pairJson", named("string"))], Box::new(named("number"))),
                            ),
                        ],
                        "string",
                    ),
                    method(
                        "sandboxJsBridge",
                        vec![
                            arg("method", named("string")),
                            arg("args", array(named("unknown"), true)),
                            arg("hooks", named("object")),
                        ],
                        "unknown",
                    ),
                    Member {
                        optional: true,
                        ..method("sandboxModeRank", vec![arg("mode", named("string"))], "number")
                    },
                    Member {
                        optional: true,
                        ..method(
                            "sandboxPolicyIndex",
                            vec![arg("root", named("string")), arg("selectors", named("number"))],
                            "number",
                        )
                    },
                    method(
                        "sandboxResources",
                        vec![
                            arg("any", named("boolean")),
                            arg(
                                "read",
                                TsType::Callback(vec![arg("selector", named("number"))], Box::new(named("number"))),
                            ),
                        ],
                        "number",
                    ),
                ],
            }
        }
    }
    struct Backend;
    impl Declaration for Backend {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "RustBackend",
                docs: &[],
                generic: vec![],
                ty: TsType::Union(vec![literal("native"), literal("wasm")]),
            }
        }
    }
    module.item::<BindingContract>();
    module.item::<Backend>();
    super::super::runtime::RuntimeSlot {
        ty: "SandboxRustRuntime",
        backend_ty: "RustBackend",
        getter: "getSandboxRuntime",
        require: "requireSandboxRuntime",
        missing: "@alvin0/ai-agent-sdk-sandbox requires a native or WASM Rust runtime",
        install_checks: &["sandboxCall", "sandboxResources", "sandboxJsBridge"],
        has_finalize_option: true,
        untyped_binding: false,
    }
    .emit(module);
}
