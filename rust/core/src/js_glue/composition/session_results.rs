use super::session_config::{hook, set_defined};
use crate::js_glue::{Js, JsResult, Type, composition_helpers::public_message, promise::promise, session::freeze};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.get(args, "0")?;
    let hooks = js.get(args, "1")?;
    let input = js.get(args, "2")?;
    match js.text(&action).as_deref() {
        Some("code") => code(js, &hooks, js.get(&input, "0")?),
        Some("cause") => cause(js, &hooks, js.get(&input, "0")?),
        Some("failure") => failure(
            js,
            &hooks,
            (js.get(&input, "0")?, js.get(&input, "1")?, js.get(&input, "2")?),
        ),
        Some("report") => report(js, hooks, &input),
        Some("result") => result(js, hooks, &input),
        _ => Err(js.error("TypeError", "Unknown runtime session result operation")),
    }
}

fn report<J: Js>(js: J, hooks: J::Value, input: &J::Value) -> JsResult<J> {
    let host = js.get(input, "0")?;
    let legacy = js.get(input, "1")?;
    let sources = js.get(input, "2")?;
    let signal = js.get(input, "3")?;
    promise(js, |scope| async move {
        let pair = js.call(&js.global_value("Promise")?, "all", &[js.array(&[legacy, sources])?])?;
        let pair = scope.wait_result(Ok(pair)).await?;
        let previous = js.get(&pair, "0")?;
        let record = hook(
            js,
            &hooks,
            "createRunTerminalRecord",
            &[previous.clone(), js.get(&pair, "1")?],
        )?;
        let port = js.get(&host, "observation")?;
        let terminal = js.call(&port, "checkpointTerminal", &[record.clone(), signal])?;
        let terminal = scope.wait_result(Ok(terminal)).await?;
        hook(
            js,
            &hooks,
            "finalizeRuntimeRunReport",
            &[
                record,
                js.get(&previous, "delivery")?,
                terminal,
                js.record(&[
                    ("mode", js.get(&js.get(&host, "observation")?, "mode")?),
                    (
                        "requiredBoundary",
                        js.get(&js.get(&host, "observation")?, "requiredBoundary")?,
                    ),
                ])?,
            ],
        )
    })
}

fn result<J: Js>(js: J, hooks: J::Value, input: &J::Value) -> JsResult<J> {
    let legacy = js.get(input, "0")?;
    let report = js.get(input, "1")?;
    let output = js.get(input, "2")?;
    promise(js, |scope| async move {
        let result = async {
            let response = scope.wait_result(Ok(legacy)).await?;
            let final_report = scope.wait_result(Ok(report.clone())).await?;
            publish(js, &hooks, (response, final_report), output)
        }
        .await;
        match result {
            Ok(response) => Ok(response),
            Err(error) => {
                let error = js.caught(error)?;
                let final_report = scope.wait_result(Ok(report)).await?;
                let code = code(js, &hooks, error.clone())?;
                Err(js.throw(failure(js, &hooks, (error, final_report, code))?))
            }
        }
    })
}

fn publish<J: Js>(js: J, hooks: &J::Value, (response, report): (J::Value, J::Value), output: J::Value) -> JsResult<J> {
    let message = js.get(&response, "message")?;
    let recovered = !js.nullish(&message)
        && js.equal(&js.get(&js.get(&message, "source")?, "kind")?, &js.string("app"))
        && js.equal(
            &js.get(&js.get(&js.get(&response, "message")?, "source")?, "producer")?,
            &js.string("terminal-recovery"),
        );
    if !js.equal(&js.get(&report, "status")?, &js.string("success")) && !recovered {
        let errors = js.get(&report, "errors")?;
        let last = js.call(&errors, "at", &[js.number(-1.0)])?;
        let code = js.opt_get(&last, "code")?;
        let code = if js.nullish(&code) {
            js.string("AGENT_RUN_FAILED")
        } else {
            code
        };
        return Err(js.throw(failure(js, hooks, (js.undefined(), report, code))?));
    }
    let output = js.invoke(&output, &js.undefined(), &[])?;
    let result = js.record(&[
        ("runId", js.get(&report, "runId")?),
        ("traceId", js.get(&report, "traceId")?),
        ("completed", js.get(&js.get(&response, "outcome")?, "completed")?),
        (
            "stopReason",
            js.get(&js.get(&js.get(&response, "outcome")?, "reason")?, "kind")?,
        ),
        ("endReason", js.get(&js.get(&response, "outcome")?, "reason")?),
        ("text", js.get(&response, "text")?),
    ])?;
    set_defined(js, &result, "output", output)?;
    if !js.is_undefined(&js.get(&response, "message")?) {
        js.define(
            &result,
            "message",
            &public_message::message(js, hooks, &js.get(&response, "message")?)?,
        )?;
    }
    js.define(&result, "usage", &js.get(&report, "usage")?)?;
    js.define(&result, "report", &report)?;
    freeze(js, result)
}

fn code<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let value = hook(js, hooks, "diagnosticErrorCode", &[input])?;
    Ok(if js.nullish(&value) {
        js.string("AGENT_RUN_FAILED")
    } else {
        value
    })
}

fn cause<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let value = hook(js, hooks, "diagnosticErrorCode", &[input])?;
    if js.is_undefined(&value) {
        return Ok(value);
    }
    let error = js.new_instance("Error", &[js.string("Agent operation failed")])?;
    js.set(&error, "code", &value)?;
    freeze(js, error)
}

fn failure<J: Js>(js: J, hooks: &J::Value, (value, report, code): (J::Value, J::Value, J::Value)) -> JsResult<J> {
    let origin = hook(js, hooks, "diagnosticErrorCode", std::slice::from_ref(&value))?;
    let code = if js.equal(&code, &js.string("AGENT_RUN_FAILED")) && !js.nullish(&origin) {
        origin.clone()
    } else {
        code
    };
    let nested = if js.type_of(&value) == Type::Object {
        hook(js, hooks, "ownErrorField", &[value.clone(), js.string("cause")])?
    } else {
        js.undefined()
    };
    let candidate = if !js.nullish(&nested) {
        nested.clone()
    } else if js.equal(&origin, &code) {
        js.undefined()
    } else {
        value.clone()
    };
    let cause = cause(js, hooks, candidate)?;
    let stopped = js.is_instance(&nested, &js.get(hooks, "LifecycleHookStop")?)?;
    let stop = stopped.then(|| js.get(&nested, "message")).transpose()?;
    let message = crate::composition::run_failure_message(stop, |text| js.string(text));
    let options = if js.is_undefined(&cause) {
        cause
    } else {
        js.record(&[("cause", cause)])?
    };
    let error = js.construct(&js.get(hooks, "AgentRunError")?, &[message, code, report, options])?;
    hook(js, hooks, "inheritCapabilityIdentityConflict", &[error, value])
}
