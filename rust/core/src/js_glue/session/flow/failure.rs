//! The error of a finished run. Rust picks the class, the code, the message
//! and the cause. JavaScript supplies the public classes.
use super::{Js, JsResult};
use crate::js_glue::session::freeze;
use crate::{
    accounting::policy::UsageDiagnostic,
    agent_loop::run_errors,
    js_glue::diagnostic_error::{code, message},
};

const RUN_FAILED: &str = "AGENT_RUN_FAILED";

/// The error that a run error reports as its cause.
#[derive(Clone, Copy)]
enum Cause {
    /// A plain error with a fixed code and message.
    Plain(&'static str, &'static str),
    /// The same, as an error of the SDK.
    Fixed(&'static str, &'static str),
    Sdk,
    Stop,
    Type(Option<&'static str>),
    Retained,
}
#[derive(Clone, Copy)]
enum Failure {
    Capacity,
    Caused(Cause),
}

fn rule(kind: &str) -> Option<Failure> {
    use Cause::{Fixed, Plain};
    use Failure::{Capacity, Caused};
    Some(match kind {
        "memory" | "ledger-limit" => Caused(Cause::Sdk),
        "runtime-aborted" => Caused(Fixed("RUNTIME_OPERATION_ABORTED", run_errors::RUNTIME_ABORTED)),
        "usage-required" => Caused(Plain(
            UsageDiagnostic::Required.code(),
            UsageDiagnostic::Required.message(),
        )),
        "audit-unavailable" => Caused(Plain("OBSERVABILITY_AUDIT_UNAVAILABLE", run_errors::AUDIT_UNAVAILABLE)),
        "history-limit" => Capacity,
        "event-buffer-overflow" => Caused(Fixed("LEDGER_LIMIT_EXCEEDED", run_errors::EVENT_BUFFER_OVERFLOW)),
        "lifecycle-stopped" => Caused(Cause::Stop),
        "program-tool-choice" | "invalid-reply" => Caused(Cause::Type(None)),
        "invalid-continuation" => Caused(Cause::Type(Some(run_errors::INVALID_CONTINUATION))),
        "host-failure" => Caused(Cause::Retained),
        _ => return None,
    })
}

/// The failure of a publication, if it carries one.
pub(super) fn found<J: Js>(js: J, result: &J::Value) -> JsResult<J, Option<J::Value>> {
    let failure = js.get_static(result, "failure")?;
    Ok((!js.nullish(&failure)).then_some(failure))
}

/// The public error of a failure. `host` holds the classes and `errors` the
/// values that callbacks threw during the run.
pub(super) fn error<J: Js>(js: J, host: &J::Value, [failure, response, errors]: [&J::Value; 3]) -> JsResult<J> {
    let kind = js.text(&js.get_static(failure, "kind")?).unwrap_or_default();
    let Some(rule) = rule(&kind) else {
        return Err(js.error("Error", "Unknown run failure"));
    };
    let report = js.get_static(response, "report")?;
    let text = || js.get_static(failure, "message");
    match rule {
        Failure::Capacity => {
            let cause = js.new_instance("RangeError", &[text()?])?;
            run_error(js, host, [text()?, js.string(RUN_FAILED), report], cause)
        }
        Failure::Caused(cause) => reported(js, host, source(js, host, cause, [failure, errors])?, report),
    }
}

fn source<J: Js>(js: J, host: &J::Value, cause: Cause, [failure, errors]: [&J::Value; 2]) -> JsResult<J> {
    let text = || js.get_static(failure, "message");
    let class = |name| js.get_static(host, name);
    match cause {
        Cause::Plain(code, text) => {
            let error = js.new_instance("Error", &[js.string(text)])?;
            js.set_static(&error, "code", &js.string(code))?;
            Ok(error)
        }
        Cause::Fixed(code, text) => js.construct(&class("AgentSdkError")?, &[js.string(text), js.string(code)]),
        Cause::Sdk => js.construct(&class("AgentSdkError")?, &[text()?, js.get_static(failure, "code")?]),
        Cause::Stop => js.construct(&class("LifecycleHookStop")?, &[text()?]),
        Cause::Type(None) => js.new_instance("TypeError", &[text()?]),
        Cause::Type(Some(fixed)) => js.new_instance("TypeError", &[js.string(fixed)]),
        Cause::Retained => {
            let index = js.numeric(&js.get_static(failure, "error")?).unwrap_or(-1.0);
            js.get(errors, &index.to_string())
        }
    }
}

/// What an aborted run reports. A callback of the turn that the abort cut off has its own error.
pub(super) fn aborted<J: Js>(js: J, host: &J::Value, [result, signal]: [&J::Value; 2]) -> JsResult<J> {
    let reason = js.get_static(signal, "reason")?;
    if js.truthy(&js.get_static(result, "hookAborted")?) {
        return js.construct(&js.get_static(host, "StreamAbortError")?, &[reason]);
    }
    Ok(reason)
}

/// The report of a run that ended before its signal cut it off.
pub(super) fn cut_off<J: Js>(js: J, report: J::Value) -> JsResult<J> {
    let status = js.text(&js.get_static(&report, "status")?);
    if !matches!(status.as_deref(), Some("success" | "error")) {
        return Ok(report);
    }
    let coverage = js.get_static(&js.get_static(&report, "usage")?, "coverage")?;
    let unbilled = js.get_static(&coverage, "possiblyBilledAttemptsWithoutUsage")?;
    let row = js.record_static(&[
        ("code", js.string("OPERATION_FAILED")),
        ("stage", js.string("agent-run")),
        ("message", js.string("Agent operation failed")),
        ("usageCoverage", coverage),
        ("possiblyBilledAttemptsWithoutUsage", unbilled),
    ])?;
    let errors = js.call_static(&js.get_static(&report, "errors")?, "concat", &[freeze(js, row)?])?;
    let amended = js.record_static(&[])?;
    js.spread(&amended, report)?;
    js.set_static(&amended, "status", &js.string("aborted"))?;
    js.set_static(&amended, "errors", &freeze(js, errors)?)?;
    freeze(js, amended)
}

/// Wrap a thrown value in a run error with its own message and code.
pub(in crate::js_glue) fn reported<J: Js>(js: J, host: &J::Value, cause: J::Value, report: J::Value) -> JsResult<J> {
    let text = message(js, cause.clone());
    let code = code(js, cause.clone(), js.get_static(host, "diagnosticErrorCode")?)?;
    let code = if js.nullish(&code) { js.string(RUN_FAILED) } else { code };
    run_error(js, host, [text, code, report], cause)
}

fn run_error<J: Js>(js: J, host: &J::Value, [text, code, report]: [J::Value; 3], cause: J::Value) -> JsResult<J> {
    let options = js.record_static(&[("cause", cause)])?;
    js.construct(&js.get_static(host, "AgentRunError")?, &[text, code, report, options])
}
