use super::{
    runtime::{BridgeMethod, CallbackArguments, LazyFunction, factory},
    shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks},
};
use crate::{
    facades::{Binding::Value, Module, applied, field, link, named},
    render::{Argument as TsArgument, Declaration, Generic, Item, Member, MemberFormat, Syntax, Type, literal},
};

fn optional_string() -> Type {
    Type::Union(vec![named("string"), named("undefined")])
}

fn callback_map() -> Type {
    applied("Map", vec![named("string"), named("Callback")])
}

fn effect() -> Type {
    Type::Callback(
        vec![
            arg("kind", named("string"), false),
            arg("value", named("unknown"), false),
        ],
        Box::new(named("unknown")),
    )
}

fn arg(name: &'static str, ty: Type, optional: bool) -> TsArgument {
    TsArgument {
        name,
        ty,
        optional,
        rest: false,
    }
}

fn generic() -> Vec<Generic> {
    vec![Generic {
        name: "T",
        constraint: None,
        default: None,
    }]
}

struct Callback;
impl Declaration for Callback {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Callback",
            docs: &[],
            generic: vec![],
            ty: Type::Callback(
                vec![
                    arg("input", named("unknown"), false),
                    arg("signal", named("AbortSignal"), false),
                ],
                Box::new(named("unknown")),
            ),
        }
    }
}

struct Bridge;
impl Declaration for Bridge {
    fn declaration() -> Item {
        let values = || {
            vec![
                arg("operation", named("string"), false),
                arg("input", named("unknown"), false),
            ]
        };
        let mut policy = values();
        policy.push(arg("effect", effect(), true));
        let mut run = values();
        run.extend([
            arg(
                "options",
                Type::Object(vec![field("callbacks", callback_map(), false, false, &[])]),
                false,
            ),
            arg("signal", named("AbortSignal"), true),
        ]);
        Item::Interface {
            exported: false,
            name: "Bridge",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "glue",
                    Type::Callback(
                        vec![
                            arg("operation", named("string"), false),
                            arg("args", Type::Array(Box::new(named("unknown")), false), false),
                            arg("hooks", named("object"), false),
                        ],
                        Box::new(named("unknown")),
                    ),
                    false,
                    true,
                    &[],
                ),
                method("policy", policy, named("T")),
                method("run", run, applied("Promise", vec![named("T")])),
            ],
        }
    }
}

fn method(name: &'static str, params: Vec<TsArgument>, result: Type) -> Member {
    Member {
        name,
        optional: false,
        docs: &[],
        format: MemberFormat::Method,
        ty: Type::Syntax(Syntax::GenericCallback(generic(), params, Box::new(result))),
    }
}

struct Provider;
impl Declaration for Provider {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "Provider",
            docs: &[],
            generic: vec![],
            ty: Type::Union(["codex", "copilot", "antigravity"].into_iter().map(literal).collect()),
        }
    }
}

struct Credential;
impl Declaration for Credential {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Credential",
            docs: &[],
            generic: vec![],
            ty: Type::Syntax(Syntax::GenericCallback(
                generic(),
                vec![
                    arg("operation", named("string"), false),
                    arg("provider", named("Provider"), false),
                    arg("location", named("string"), false),
                    arg(
                        "input",
                        Type::Object(vec![
                            field(
                                "expected",
                                Type::Union(vec![named("string"), named("null")]),
                                false,
                                true,
                                &[],
                            ),
                            field("encoded", optional_string(), false, true, &[]),
                        ]),
                        false,
                    ),
                    arg("signal", named("AbortSignal"), true),
                    arg(
                        "lockedTask",
                        Type::Callback(vec![], Box::new(applied("Promise", vec![named("unknown")]))),
                        true,
                    ),
                ],
                Box::new(applied("Promise", vec![named("T")])),
            )),
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("ModelAdapter")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("dirname"), Value("resolve")], "node:path");
    let files = [
        "acquireLock",
        "isSymlink",
        "prepareDirectory",
        "readCredential",
        "replaceCredentialText",
    ];
    link(
        module,
        false,
        &files.into_iter().map(Value).collect::<Vec<_>>(),
        "./credential-file.ts",
    );
    module.item::<Callback>();
    module.item::<Bridge>();
    module.item::<Provider>();
    factory(module, "bridge", false, "auth-node", "Bridge");
    checked_glue(module);
    bridge_methods(module);
    hooks(
        module,
        "pathHooks",
        &[
            Capability::Binding("policy"),
            Capability::Binding("resolve"),
            Capability::MethodGetter("cwd", "process", "cwd"),
            Capability::Getter("environment", "process", "env"),
        ],
    );
    let env = applied(
        "Readonly",
        vec![applied("Record", vec![named("string"), optional_string()])],
    );
    dispatch(
        module,
        "authPath",
        vec![
            Parameter::required("provider", named("Provider")),
            Parameter::required("explicit", optional_string()),
            Parameter::required(
                "options",
                Type::Object(vec![
                    field("cwd", named("string"), false, true, &[]),
                    field("env", env, false, true, &[]),
                ]),
            ),
            Parameter::required("variable", named("string")),
            Parameter::required("defaultPath", named("string")),
        ],
        named("string"),
        Hooks::Named("pathHooks"),
        ResultShape::Cast,
    );
    dispatch(
        module,
        "validateRevision",
        vec![
            Parameter::required("provider", named("Provider")),
            Parameter::required("expected", Type::Union(vec![named("string"), named("null")])),
        ],
        named("void"),
        Hooks::Inline(vec![
            Capability::Binding("policy"),
            Capability::Binding("AgentSdkError"),
        ]),
        ResultShape::Discard,
    );
    dispatch(
        module,
        "encodeCredential",
        vec![Parameter::required("value", named("unknown"))],
        optional_string(),
        Hooks::Inline(vec![]),
        ResultShape::Cast,
    );

    let mut capabilities = files.into_iter().map(Capability::Binding).collect::<Vec<_>>();
    capabilities.extend([
        Capability::Binding("dirname"),
        Capability::PropertyIs("windows", "process", "platform", "win32"),
        Capability::Alias("run", "credentialTask"),
    ]);
    super::shapes::hooks_factory(module, "credentialHooks", &capabilities);
    module.item::<Credential>();
    LazyFunction {
        name: "credential",
        signature: Signature {
            generic: generic(),
            params: vec![Parameter::rest(
                "args",
                applied("Parameters", vec![named("Credential")]),
            )],
            result: applied("Promise", vec![named("T")]),
        },
        function_type: "Credential",
        binding: "nodeGlue",
        initializer: "authCredentialFactory",
        hooks: "credentialHooks",
    }
    .emit(module);
}

fn checked_glue(module: &mut Module) {
    super::runtime::checked_glue(
        module,
        "bridge",
        "The auth-node package requires the core Rust runtime with Node glue",
    );
}

fn bridge_methods(module: &mut Module) {
    for (name, method, prefix, args, params, result, exported) in [
        (
            "policy",
            "policy",
            Some("auth."),
            CallbackArguments::Ordered,
            vec![Parameter::optional("effect", effect())],
            named("T"),
            true,
        ),
        (
            "task",
            "run",
            Some("auth."),
            CallbackArguments::MapOptions,
            vec![
                Parameter::required("callbacks", callback_map()),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            applied("Promise", vec![named("T")]),
            true,
        ),
        (
            "credentialTask",
            "run",
            None,
            CallbackArguments::MapOptions,
            vec![
                Parameter::required("callbacks", callback_map()),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            applied("Promise", vec![named("T")]),
            false,
        ),
    ] {
        let mut parameters = vec![
            Parameter::required("operation", named("string")),
            Parameter::required("input", named("object")),
        ];
        parameters.extend(params);
        BridgeMethod {
            name,
            method,
            prefix,
            args,
            visibility: exported,
            factory: "bridge",
            signature: Signature {
                generic: generic(),
                params: parameters,
                result,
            },
        }
        .emit(module);
    }
}

fn dispatch(
    module: &mut Module,
    name: &'static str,
    params: Vec<Parameter>,
    result: Type,
    hooks: Hooks,
    shape: ResultShape,
) {
    let action = if name == "validateRevision" {
        "authRevision"
    } else if name == "encodeCredential" {
        "authEncode"
    } else {
        name
    };
    let args = params.iter().map(|param| Argument::Binding(param.name)).collect();
    Forward {
        name,
        comments: &[],
        signature: Signature::new(params, result),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: action,
            packet: Packet::Array(args),
            hooks,
            tail: vec![],
        },
        result: shape,
    }
    .emit(module);
}
