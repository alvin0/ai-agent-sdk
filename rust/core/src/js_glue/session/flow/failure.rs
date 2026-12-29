//! The error of a finished run. Rust picks the class, the code, the message
//! and the cause. JavaScript supplies the public classes.
use super::{Js, JsResult};
use crate::js_glue::session::freeze;
use crate::run_engine::settlement::publication::{Disposition, Interruption};
use crate::{
    agent_loop::run_errors::{Cause, Diagnosis},
    js_glue::diagnostic_error::{code, message},
};

const RUN_FAILED: &str = "AGENT_RUN_FAILED";

pub(super) fn terminal<J: Js>(js: J, mask: J::Value) -> JsResult<J> {
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(&mask));
    let f = crate::run_engine::host_plan::codes::TerminalFacts::from_bits(bits);
    let plan = Disposition::from_receipts(f.failed, f.release, f.close, f.hook_aborted);
    let data = serde_json::to_string(&plan).map_err(|_| js.error("Error", "Invalid terminal disposition"))?;
    Ok(js.string(&data))
}

pub(super) fn interrupted<J: Js>(js: J, host: &J::Value, [hook, signal, report]: [J::Value; 3]) -> JsResult<J> {
    let result = js.record_static(&[("hookAborted", hook)])?;
    let cause = aborted(js, host, [&result, &signal])?;
    js.record_static(&[("cause", cause), ("report", cut_off(js, report)?)])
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
    use serde::Deserialize;
    let label = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&kind);
    let diagnosis = Diagnosis::deserialize(label).map_err(|_| js.error("Error", "Unknown run failure"))?;
    let report = js.get_static(response, "report")?;
    let text = || js.get_static(failure, "message");
    let class = |name| js.get_static(host, name);
    let cause = match diagnosis.cause() {
        Cause::Capacity => {
            let cause = js.new_instance("RangeError", &[text()?])?;
            return run_error(js, host, [text()?, js.string(RUN_FAILED), report], cause);
        }
        Cause::Diagnostic(code, text) => {
            let error = js.new_instance("Error", &[js.string(text)])?;
            js.set_static(&error, "code", &js.string(code))?;
            Ok(error)
        }
        Cause::Fixed(code, text) => js.construct(&class("AgentSdkError")?, &[js.string(text), js.string(code)]),
        Cause::Reported => js.construct(&class("AgentSdkError")?, &[text()?, js.get_static(failure, "code")?]),
        Cause::Stop => js.construct(&class("LifecycleHookStop")?, &[text()?]),
        Cause::Invalid(None) => js.new_instance("TypeError", &[text()?]),
        Cause::Invalid(Some(fixed)) => js.new_instance("TypeError", &[js.string(fixed)]),
        Cause::Retained => {
            let index = js.numeric(&js.get_static(failure, "error")?).unwrap_or(-1.0);
            js.get(errors, &index.to_string())
        }
    }?;
    reported(js, host, cause, report)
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
    let Some(change) = Interruption::after(status.as_deref()) else {
        return Ok(report);
    };
    let coverage = js.get_static(&js.get_static(&report, "usage")?, "coverage")?;
    let unbilled = js.get_static(&coverage, "possiblyBilledAttemptsWithoutUsage")?;
    let row = js.record_static(&[
        ("code", js.string(change.code)),
        ("stage", js.string(change.stage)),
        ("message", js.string(change.message)),
        ("usageCoverage", coverage),
        ("possiblyBilledAttemptsWithoutUsage", unbilled),
    ])?;
    let errors = js.call_static(&js.get_static(&report, "errors")?, "concat", &[freeze(js, row)?])?;
    let amended = js.record_static(&[])?;
    js.spread(&amended, report)?;
    js.set_static(&amended, "status", &js.string(change.status))?;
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
