//! Copilot support values: credential failures, error-constructor arguments, the
//! device-login scheduler, the secret redactor and the catalog snapshot freeze.

use super::values::freeze;
use crate::js_glue::{Js, JsResult, callback::bind_shared};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "credentialFailure" => credential_failure(js, input("0")?, &input("1")?, hooks),
        "exchangeErrorArgs" => error_args(js, &input("0")?, input("1")?),
        "deviceErrorArgs" => device_error_args(js, &input("0")?, &input("1")?, hooks),
        "timerOf" => {
            let timer = js.get(&input("0")?, "timer")?;
            if js.nullish(&timer) {
                js.get_static(hooks, "DEFAULT_COPILOT_TIMER")
            } else {
                Ok(timer)
            }
        }
        "notify" => {
            // A CLI's rendering must not decide whether a login succeeds.
            if let Err(error) = js.invoke(&input("0")?, &js.undefined(), &[]) {
                js.caught(error)?;
            }
            Ok(js.undefined())
        }
        "secrets" => secrets(js, hooks),
        "randomId" => random_id(js),
        _ => super::copilot_store_io::dispatch(js, action, inputs, hooks),
    }
}

fn credential_failure<J: Js>(js: J, message: J::Value, cause: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let cause = if js.is_undefined(cause) {
        js.undefined()
    } else if js.is_instance(cause, &js.get_static(hooks, "ModelError")?)? {
        safe_model_failure(js, &js.get_static(cause, "failure")?)?
    } else {
        js.call_static(hooks, "safeErrorRecord", std::slice::from_ref(cause))?
    };
    freeze(js, js.record_static(&[("message", message), ("cause", cause)])?)
}

fn safe_model_failure<J: Js>(js: J, failure: &J::Value) -> JsResult<J> {
    let record = js.record_static(&[
        ("type", js.string("ModelError")),
        (
            "message",
            js.string("provider attempt failed; inspect the stable code and request ID"),
        ),
        ("code", js.get_static(failure, "code")?),
    ])?;
    let status = js.get_static(failure, "status")?;
    if !js.is_undefined(&status) {
        js.set_static(&record, "status", &status)?;
    }
    freeze(js, record)
}

/// `[failure.message, code, failure.cause === undefined ? undefined : { cause }]` for `super(...)`.
fn error_args<J: Js>(js: J, failure: &J::Value, code: J::Value) -> JsResult<J> {
    let message = js.get_static(failure, "message")?;
    let cause = js.get_static(failure, "cause")?;
    let options = if js.is_undefined(&cause) {
        js.undefined()
    } else {
        js.record_static(&[("cause", cause)])?
    };
    js.array(&[message, code, options])
}

fn device_error_args<J: Js>(js: J, failure: &J::Value, reason: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let reason = js.text(reason).unwrap_or_default();
    let code = match reason.as_str() {
        "aborted" => js.get(&js.get_static(hooks, "MODEL_ERROR_CODES")?, "ABORTED")?,
        "denied" | "expired" | "timeout" | "failed" => {
            let key = format!("DEVICE_LOGIN_{}", reason.to_ascii_uppercase());
            js.get(&js.get_static(hooks, "COPILOT_ERROR_CODES")?, &key)?
        }
        _ => js.undefined(),
    };
    error_args(js, failure, code)
}

pub(super) fn secrets<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let state = js.record_static(&[
        ("github", js.string("")),
        ("api", js.string("")),
        ("hooks", hooks.clone()),
    ])?;
    let remember = bind_shared(js, "copilot.remember", &state, |js, [state, kind, value]| {
        if js.numeric(&js.get_static(&value, "length")?) == Some(0.0) {
            return Ok(js.undefined());
        }
        let slot = if js.text(&kind).as_deref() == Some("github") {
            "github"
        } else {
            "api"
        };
        js.set(&state, slot, &value)?;
        Ok(js.undefined())
    })?;
    let redact = bind_shared(js, "copilot.redact", &state, |js, [state, text, _]| {
        let secrets = js.array(&[js.get_static(&state, "github")?, js.get_static(&state, "api")?])?;
        let input = js.record_static(&[("text", text), ("secrets", secrets)])?;
        super::copilot_runtime::policy(
            (js, &js.get_static(&state, "hooks")?),
            "redact",
            [input, js.undefined()],
            None,
        )
    })?;
    js.record_static(&[("remember", remember), ("redact", redact)])
}

pub(super) fn random_id<J: Js>(js: J) -> JsResult<J> {
    let crypto = js.get_static(&js.global()?, "crypto")?;
    let id = js.opt_call(&crypto, "randomUUID", &[])?;
    if !js.nullish(&id) {
        return Ok(id);
    }
    let now = js.call(&js.global_value("Date")?, "now", &[])?;
    let encoded = js.call_static(&now, "toString", &[js.number(36.0)])?;
    js.call(&js.string("sdk-"), "concat", &[encoded])
}

pub(super) fn freeze_snapshot<J: Js>(js: J, snapshot: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut generation = Vec::new();
    for entry in js.elements(&js.get_static(snapshot, "generation")?)? {
        let source = js.get_static(&entry, "model")?;
        let model = js.object()?;
        js.spread(&model, source.clone())?;
        if !js.is_undefined(&js.get_static(&source, "inputModalities")?) {
            js.set_static(&model, "inputModalities", &js.get_static(hooks, "TEXT_AND_IMAGE")?)?;
        }
        let declared = js.get_static(&entry, "declaredEndpoint")?;
        let frozen = js.record_static(&[("model", freeze(js, model)?), ("declaredEndpoint", declared)])?;
        generation.push(freeze(js, frozen)?);
    }
    let generation = freeze(js, js.array(&generation)?)?;
    let mut embedding = Vec::new();
    for entry in js.elements(&js.get_static(snapshot, "embedding")?)? {
        embedding.push(freeze(js, entry)?);
    }
    let embedding = freeze(js, js.array(&embedding)?)?;
    let omitted = freeze(js, js.get_static(snapshot, "omitted")?)?;
    freeze(
        js,
        js.record_static(&[
            ("generation", generation),
            ("embedding", embedding),
            ("omitted", omitted),
        ])?,
    )
}
