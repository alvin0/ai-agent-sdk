use super::super::{DefaultValue, Module, Parameter, Signature, Type, applied, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ResolvedRetryPolicy], [RetryPolicyConfig]] from "../../contract/retry-policy.ts");
    ts_link!(module, type_only [[RequestErrorContext]] from "./event-types.ts");
    ts_link!(module, mixed [[retryHost]] from "./retry-host.ts");
    struct RequestRetryOptions;
    impl Declaration for RequestRetryOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "RequestRetryOptions",
                docs: &["How `requestRetryHook` decides and waits."],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "policy",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("RetryPolicyConfig"), named("ResolvedRetryPolicy")]),
                        docs: &[
                            "Which failure codes retry, how many retries one outage may use",
                            "(`maxRetries`), and the backoff between them. A provider `retry-after` is",
                            "a floor under the backoff, never a replacement for it: an overloaded",
                            "provider answering `retry-after: 1` must not burn every retry in seconds.",
                            "One above `backoff.maxDelayMs` fails the request rather than retrying",
                            "early (an `always` policy waits its own backoff instead). Even an",
                            "`always` policy never retries what the loop itself decided",
                            "(`STEP_REJECTED`, `CHECKPOINT_FAILED`, `INVALID_TOOL_CALL`): repeating",
                            "the request cannot change those. Defaults to the SDK's normal policy.",
                        ],
                    },
                    Member {
                        name: "maxRetriesPerTurn",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[
                            "Retries the turn may spend across all its outages. Defaults to three",
                            "outages' worth of a normal policy's `maxRetries`, and is unbounded under",
                            "an `always` policy.",
                        ],
                    },
                    Member {
                        name: "deadlineAt",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("number"), Type::Callback(vec![], Box::new(named("number")))]),
                        docs: &["Epoch milliseconds no wait may end past; such a retry fails instead."],
                    },
                    Member {
                        name: "random",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(named("number"))),
                        docs: &["Jitter sample in `[0, 1)`; injectable so tests can be deterministic."],
                    },
                    Member {
                        name: "wait",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "delayMs",
                                    optional: false,
                                    rest: false,
                                    ty: named("number"),
                                },
                                Argument {
                                    name: "signal",
                                    optional: false,
                                    rest: false,
                                    ty: named("AbortSignal"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &["Waits out one delay, settling early when the signal aborts. Injectable for tests."],
                    },
                ],
            }
        }
    }
    module.item::<RequestRetryOptions>();
    emit_forward(
        module,
        Forward {
            name: "requestRetryHook",
            docs: &[
                "Build an `onRequestError` hook from a retry policy.",
                "@param options - policy, limits, and injectable clock helpers.",
                "@returns a hook answering `'retry'` after waiting, or `'fail'`.",
            ],
            signature: Signature {
                params: vec![Parameter::defaulted(
                    "options",
                    named("RequestRetryOptions"),
                    DefaultValue::EmptyObject,
                )],
                generic: vec![],
                result: Type::Callback(
                    vec![Argument {
                        name: "context",
                        optional: false,
                        rest: false,
                        ty: named("RequestErrorContext"),
                    }],
                    Box::new(applied(
                        "Promise",
                        vec![Type::Union(vec![
                            crate::render::literal("retry"),
                            crate::render::literal("fail"),
                        ])],
                    )),
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("retryHost"),
            construct: false,
            arguments: &[Slot::Value("options")],
            result: ResultMode::Return,
        },
    );
}
