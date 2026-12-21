//! Integration operation evidence: one logical phase per operation and one per attempt, each
//! reporting its start and a single terminal outcome to an observational logger.

use super::super::{Js, JsResult, callback::callback_with};
use super::{arg, policy};

const OUTCOMES: [(&str, &str); 3] = [("success", "success"), ("fail", "error"), ("abort", "aborted")];

/// `beginStdioServerOperation(logger, operation)`.
pub(super) fn begin<J: Js>(js: J, hooks: &J::Value, logger: J::Value, operation: J::Value) -> JsResult<J> {
    let facts = js.record(&[("operation", operation), ("operationId", uuid(js)?)])?;
    let logical = phase(js, hooks, (&logger, "logical"), facts.clone())?;
    let result = js.object()?;
    js.spread(&result, logical)?;
    let state = js.record(&[("hooks", hooks.clone()), ("logger", logger), ("facts", facts)])?;
    let attempt = callback_with(js, &state, |js, state, args| {
        let facts = js.object()?;
        js.spread(&facts, js.get(&state, "facts")?)?;
        js.set(&facts, "attemptId", &uuid(js)?)?;
        js.set(&facts, "attemptNumber", &arg(js, args, 0))?;
        phase(
            js,
            &js.get(&state, "hooks")?,
            (&js.get(&state, "logger")?, "attempt"),
            facts,
        )
    })?;
    js.set(&result, "attempt", &attempt)?;
    Ok(result)
}

fn uuid<J: Js>(js: J) -> JsResult<J> {
    js.call(&js.global_value("crypto")?, "randomUUID", &[])
}

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.call(&js.global_value("performance")?, "now", &[])?)
        .unwrap_or(f64::NAN))
}

fn phase<J: Js>(js: J, hooks: &J::Value, (logger, kind): (&J::Value, &str), facts: J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("logger", logger.clone()),
        ("kind", js.string(kind)),
        ("facts", facts),
        ("started", js.number(now(js)?)),
        ("ended", js.boolean(false)),
    ])?;
    signal(js, &state, "start", (js.undefined(), js.undefined()))?;
    let result = js.object()?;
    for (name, status) in OUTCOMES {
        let bound = js.record(&[("state", state.clone()), ("status", js.string(status))])?;
        let member = callback_with(js, &bound, move |js, bound, args| {
            let code = if name == "fail" {
                arg(js, args, 0)
            } else {
                js.undefined()
            };
            signal(
                js,
                &js.get(&bound, "state")?,
                "terminal",
                (js.get(&bound, "status")?, code),
            )?;
            Ok(js.undefined())
        })?;
        js.set(&result, name, &member)?;
    }
    Ok(result)
}

fn signal<J: Js>(js: J, state: &J::Value, suffix: &str, (status, code): (J::Value, J::Value)) -> JsResult<J, ()> {
    let input = js.object()?;
    js.spread(&input, js.get(state, "facts")?)?;
    let kind = js.text(&js.get(state, "kind")?).unwrap_or_default();
    js.set(&input, "kind", &js.string(&format!("{kind}-{suffix}")))?;
    js.set(&input, "ended", &js.get(state, "ended")?)?;
    js.set(&input, "status", &status)?;
    js.set(&input, "code", &code)?;
    let started = js.numeric(&js.get(state, "started")?).unwrap_or(f64::NAN);
    js.set(&input, "duration", &js.number(now(js)? - started))?;
    let record = policy(js, &js.get(state, "hooks")?, "mcpServer.evidence", input)?;
    if !js.truthy(&record) {
        return Ok(());
    }
    if suffix == "terminal" {
        js.set(state, "ended", &js.boolean(true))?;
    }
    let logger = js.get(state, "logger")?;
    if js.nullish(&logger) {
        return Ok(());
    }
    let logged = (|| {
        let level = js.text(&js.get(&record, "level")?).unwrap_or_default();
        js.call(
            &logger,
            &level,
            &[js.get(&record, "message")?, js.get(&record, "fields")?],
        )
    })();
    if let Err(error) = logged {
        js.caught(error)?;
    }
    Ok(())
}

/// `safeChildLogger(logger, scope)`: a scoped child, or `undefined` when the logger cannot make one.
pub(super) fn child_logger<J: Js>(js: J, logger: &J::Value, scope: J::Value) -> J::Value {
    let child = (|| {
        if js.nullish(logger) {
            return Ok(js.undefined());
        }
        js.call(logger, "child", &[js.record(&[("integrationScope", scope)])?])
    })();
    child.unwrap_or_else(|error| {
        let _ = js.caught(error);
        js.undefined()
    })
}
