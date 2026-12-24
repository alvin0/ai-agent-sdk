use super::forward::{Operation, ResultView};
use crate::facades::{
    Binding::{Type, Value},
    Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat, Type as TsType};

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    link(module, false, &[Value("PROVIDER_CONFORMANCE_DEFAULTS")], "./config.ts");
    link(
        module,
        false,
        &[
            Type("ProviderConformanceCheck"),
            Type("ProviderConformanceCheckId"),
            Type("ProviderConformanceOptions"),
            Type("ProviderConformanceReport"),
        ],
        "./types.ts",
    );

    super::errors::message_error(module, "ConformanceAssertionError", None);
    super::errors::message_error(module, "ConformanceTimeoutError", Some("conformance case timed out"));
    super::errors::reported_error(
        module,
        "ProviderConformanceError",
        "ProviderConformanceReport",
        "reportGlue",
        "message",
    );
    module.item::<ResolvedConformanceTimeouts>();
    module.item::<ConformanceCheckCollector>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("ConformanceAssertionError"),
            Hook::Value("ConformanceTimeoutError"),
            Hook::Alias("config", "PROVIDER_CONFORMANCE_DEFAULTS"),
        ],
    );
    super::runtime::packet_call(module, "reportGlue", "requireRuntime", "testkitReport", "hooks");
    wrappers(module);
}

struct ResolvedConformanceTimeouts;
impl Declaration for ResolvedConformanceTimeouts {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ResolvedConformanceTimeouts",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: ["caseTimeoutMs", "startupTimeoutMs", "closeTimeoutMs"]
                .into_iter()
                .map(|key| field(key, named("number"), true, false, &[]))
                .collect(),
        }
    }
}

struct ConformanceCheckCollector;
impl Declaration for ConformanceCheckCollector {
    fn declaration() -> Item {
        let id = || argument("id", named("ProviderConformanceCheckId"));
        Item::Interface {
            exported: true,
            name: "ConformanceCheckCollector",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "checks",
                    TsType::Array(Box::new(named("ProviderConformanceCheck")), false),
                    true,
                    false,
                    &[],
                ),
                method(
                    "check",
                    vec![
                        id(),
                        argument("task", callback(TsType::Union(vec![promise("void"), named("void")]))),
                    ],
                    promise("void"),
                ),
                method(
                    "record",
                    vec![
                        id(),
                        Argument {
                            optional: true,
                            ..argument("error", named("unknown"))
                        },
                    ],
                    named("void"),
                ),
            ],
        }
    }
}

fn callback(result: TsType) -> TsType {
    TsType::Callback(vec![], Box::new(result))
}

fn promise(ty: &'static str) -> TsType {
    applied("Promise", vec![named(ty)])
}

fn argument(name: &'static str, ty: TsType) -> Argument {
    Argument {
        name,
        ty,
        optional: false,
        rest: false,
    }
}

fn method(name: &'static str, args: Vec<Argument>, result: TsType) -> Member {
    Member {
        name,
        ty: TsType::Callback(args, Box::new(result)),
        format: MemberFormat::Method,
        optional: false,
        docs: &[],
    }
}

fn wrappers(module: &mut Module) {
    let entry = "reportGlue";
    let forward = |module: &mut Module, name, operation, params, result| {
        Operation {
            entry,
            name,
            operation,
            comments: &[],
            signature: Signature::new(params, result),
            view: ResultView::Plain,
        }
        .emit_arrow(module);
    };
    forward(
        module,
        "createCheckCollector",
        "collector",
        vec![],
        named("ConformanceCheckCollector"),
    );
    forward(
        module,
        "assembleReport",
        "assemble",
        vec![Parameter::required(
            "checks",
            TsType::Array(Box::new(named("ProviderConformanceCheck")), true),
        )],
        named("ProviderConformanceReport"),
    );
    forward(
        module,
        "resolveTimeouts",
        "timeouts",
        vec![Parameter::required("options", named("ProviderConformanceOptions"))],
        named("ResolvedConformanceTimeouts"),
    );
    let generic = |params, result| Signature {
        generic: vec![Generic {
            name: "T",
            constraint: None,
            default: None,
        }],
        params,
        result,
    };
    super::forward::call_operation(
        module,
        entry,
        "within",
        "within",
        generic(
            vec![
                Parameter::required("promise", promise("T")),
                Parameter::required("timeoutMs", named("number")),
            ],
            promise("T"),
        ),
        true,
    );
    super::forward::assertion(module, "assert", entry, "assert");
    super::forward::call_operation(
        module,
        entry,
        "required",
        "required",
        generic(
            vec![Parameter::required(
                "value",
                TsType::Union(vec![named("T"), named("undefined")]),
            )],
            named("T"),
        ),
        false,
    );
    super::forward::call_operation(
        module,
        entry,
        "callFixture",
        "fixture",
        generic(vec![Parameter::required("callback", callback(named("T")))], named("T")),
        false,
    );
    forward(
        module,
        "assertPolicy",
        "assertPolicy",
        vec![
            Parameter::required("operation", named("string")),
            Parameter::required("input", named("unknown")),
        ],
        named("void"),
    );
    forward(
        module,
        "checkEvidence",
        "evidence",
        vec![Parameter::optional("error", named("unknown"))],
        TsType::Object(vec![
            field("failed", named("boolean"), false, false, &[]),
            field(
                "detail",
                TsType::Union(vec![named("string"), named("undefined")]),
                false,
                false,
                &[],
            ),
        ]),
    );
}
