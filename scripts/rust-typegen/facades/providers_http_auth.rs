use super::super::Binding::{Type, Value};
use super::super::{Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat, Type as Ty, literal};

pub(super) fn configurable_auth(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("AgentSdkError"),
            Value("ModelError"),
            Type("ModelInvocationContext"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("observeCredentialOperation")],
        "../observation/operations.ts",
    );
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(
        module,
        false,
        &[
            Type("CredentialSource"),
            Type("AuthScheme"),
            Type("HttpProviderOptions"),
            Type("ResolvedAuth"),
        ],
        "./http-options.ts",
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "AuthHost",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("displayName", named("string"), true, false, &[]),
                field(
                    "options",
                    applied(
                        "Pick",
                        vec![applied("HttpProviderOptions", vec![named("object")]), literal("auth")]
                    ),
                    true,
                    false,
                    &[]
                )
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "AuthScope",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "signal",
                    Ty::Union(vec![named("AbortSignal"), named("undefined")]),
                    false,
                    false,
                    &[]
                ),
                field(
                    "context",
                    Ty::Union(vec![named("ModelInvocationContext"), named("undefined")]),
                    false,
                    false,
                    &[]
                )
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "AuthEffects",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("count", named("number"), false, false, &[]),
                Member {
                    name: "scheme",
                    ty: Ty::Callback(
                        vec![Argument {
                            name: "index",
                            ty: named("unknown"),
                            rest: false,
                            optional: false
                        }],
                        Box::new(applied("Promise", vec![named("number")]))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                },
                Member {
                    name: "collect",
                    ty: Ty::Callback(
                        vec![Argument {
                            name: "resolved",
                            ty: Ty::Array(Box::new(named("number")), false),
                            rest: false,
                            optional: false
                        }],
                        Box::new(named("ResolvedAuth"))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                }
            ]
        }
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Value("ModelError"),
            Hook::Value("observeCredentialOperation"),
        ],
    );
    Call {
        name: "unionByName",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required(
                    "entries",
                    Ty::Array(
                        Box::new(applied(
                            "Readonly",
                            vec![applied("Record", vec![named("string"), named("string")])],
                        )),
                        true,
                    ),
                ),
                Parameter::required("kind", Ty::Union(vec![literal("header"), literal("query param")])),
            ],
            result: applied(
                "Readonly",
                vec![applied("Record", vec![named("string"), named("string")])],
            ),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("authUnion"),
            Arg::Array(vec![Arg::Ref("entries"), Arg::Ref("kind")]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    Call {
        name: "credential",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("source", named("CredentialSource")),
                Parameter::required("displayName", named("string")),
                Parameter::required("label", named("string")),
                Parameter::required("scope", named("AuthScope")),
            ],
            result: applied("Promise", vec![named("string")]),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("authCredential"),
            Arg::Array(vec![
                Arg::Ref("source"),
                Arg::Ref("displayName"),
                Arg::Ref("label"),
                Arg::Ref("scope"),
            ]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    Call {
        name: "authSchemeResolved",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("host", applied("Pick", vec![named("AuthHost"), literal("displayName")])),
                Parameter::required("auth", named("AuthScheme")),
                Parameter::required("provider", named("string")),
                Parameter::required("scope", named("AuthScope")),
            ],
            result: applied("Promise", vec![named("ResolvedAuth")]),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("authScheme"),
            Arg::Array(vec![
                Arg::Ref("host"),
                Arg::Ref("auth"),
                Arg::Ref("provider"),
                Arg::Ref("scope"),
            ]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    Call {
        name: "authEffects",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("host", named("AuthHost")),
                Parameter::required("provider", named("string")),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::optional("context", named("ModelInvocationContext")),
            ],
            result: named("AuthEffects"),
        },
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![
            Arg::Text("authEffects"),
            Arg::Array(vec![
                Arg::Ref("host"),
                Arg::Ref("provider"),
                Arg::Ref("signal"),
                Arg::Ref("context"),
            ]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
}
