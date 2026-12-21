use super::{
    Binding::Value, Body, DefaultValue, Function, Module, Parameter, Registry, Signature, applied, link, named,
};
use crate::render::{Generic, Type};

pub(super) const OUTPUTS: Registry = &[("packages/core/src/stream/idle-timeout.ts", idle_timeout)];

fn idle_timeout(module: &mut Module) {
    link(
        module,
        false,
        &[Value("runHostEffect")],
        "../internal/rust-host/async-iterator.ts",
    );
    link(
        module,
        false,
        &[Value("leafPolicy"), Value("numberFact")],
        "../internal/rust-host/leaf.ts",
    );
    Function {
        name: "withIdleTimeout",
        comments: &[
            "Wrap an async iterable so that any gap longer than `timeoutMs` between values",
            "fails instead of hanging.",
            "",
            "The timer is armed per pending read and cleared as soon as a value arrives, so",
            "a stream that keeps producing never accumulates timers. On expiry the source",
            "iterator is closed, which is what actually aborts the underlying request.",
            "@param iterable - the source stream.",
            "@param timeoutMs - maximum idle interval; non-finite or non-positive disables the watchdog.",
            "@param onTimeout - builds the error to throw, so callers keep their own taxonomy.",
            "@returns the same values, with an idle bound applied.",
        ],
        overloads: vec![],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("iterable", applied("AsyncIterable", vec![named("T")])),
                Parameter::required("timeoutMs", named("number")),
                Parameter::required("onTimeout", Type::Callback(vec![], Box::new(named("Error")))),
                Parameter::defaulted("teardownTimeoutMs", named("number"), DefaultValue::Integer(30_000)),
            ],
            result: applied("AsyncGenerator", vec![named("T")]),
        },
        body: Body::Stream(super::Stream {
            source: "iterable",
            deadline: "timeoutMs",
            close_deadline: "teardownTimeoutMs",
            on_timeout: "onTimeout",
            enabled: "idleEnabled",
            before_close: "idleTeardown",
            pull_task: "streamPull",
            close_task: "streamTeardown",
            pull_effect: "next",
            close_effect: "close",
            timeout_effect: "timeout",
            timeout_fault: "streamTimeout",
            close_error: "stream source ignored cancellation for more than ",
        }),
    }
    .emit(module);
}
