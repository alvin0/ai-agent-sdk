//! Copilot store I/O and the error-body rewriting fetch the adapter hands to the transport.

use super::values::freeze;
use crate::js_glue::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "readStore" => read_store(js, [input("0")?, input("1")?]),
        "commitStore" => commit_store(js, inputs.clone()),
        "readSnapshot" => read_snapshot(js, [input("0")?, input("1")?], hooks.clone()),
        "requireFile" => require_file(js, input("0")?, input("1")?, hooks),
        "providerFetch" => provider_fetch(js, &input("0")?, input("1")?, hooks),
        "readErrorBody" => read_error_body(js, [input("0")?, input("1")?, input("2")?], hooks),
        _ => Err(js.error("TypeError", "Unknown Copilot surface operation")),
    }
}

fn versioned<J: Js>(js: J, captured: &J::Value) -> JsResult<J, bool> {
    Ok(js.text(&js.get_static(captured, "kind")?).as_deref() == Some("versioned"))
}

fn read_store<J: Js>(js: J, [captured, operation]: [J::Value; 2]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let store = js.get_static(&captured, "store")?;
        if !versioned(js, &captured)? {
            let file = scope.wait_result(js.call_static(&store, "read", &[])).await?;
            return js.record_static(&[("file", file), ("revision", js.null())]);
        }
        let record = scope.wait_result(js.call_static(&store, "read", &[operation])).await?;
        if js.is_undefined(&record) {
            return js.record_static(&[("file", js.undefined()), ("revision", js.null())]);
        }
        js.record_static(&[
            ("file", js.get_static(&record, "value")?),
            ("revision", js.get_static(&record, "revision")?),
        ])
    })
}

fn commit_store<J: Js>(js: J, inputs: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let captured = js.get_static(&inputs, "0")?;
        let file = js.get_static(&inputs, "1")?;
        let store = js.get_static(&captured, "store")?;
        let pending = if versioned(js, &captured)? {
            let change = js.record_static(&[("value", file), ("expectedRevision", js.get_static(&inputs, "2")?)])?;
            js.call_static(&store, "commit", &[change, js.get_static(&inputs, "3")?])
        } else {
            js.call_static(&store, "write", &[file])
        };
        scope.wait_result(pending).await?;
        Ok(js.undefined())
    })
}

fn read_snapshot<J: Js>(js: J, [captured, operation]: [J::Value; 2], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        snapshot(js, &scope, [captured, operation], &hooks).await
    })
}

pub(super) async fn snapshot<J: Js>(
    js: J,
    scope: &Scope<J>,
    [captured, operation]: [J::Value; 2],
    hooks: &J::Value,
) -> JsResult<J> {
    let store = js.get_static(&captured, "store")?;
    let record = if versioned(js, &captured)? {
        scope.wait_result(js.call_static(&store, "read", &[operation])).await?
    } else {
        let value = scope.wait_result(js.call_static(&store, "read", &[])).await?;
        js.record_static(&[("value", value), ("revision", js.null())])?
    };
    let label = js.get_static(&captured, "label")?;
    let file = require_file(js, js.opt_get_static(&record, "value")?, label, hooks)?;
    let mut revision = js.opt_get_static(&record, "revision")?;
    if js.nullish(&revision) {
        revision = js.null();
    }
    let label = js.get_static(&captured, "label")?;
    freeze(
        js,
        js.record_static(&[("file", file), ("revision", revision), ("label", label)])?,
    )
}

fn require_file<J: Js>(js: J, file: J::Value, label: J::Value, hooks: &J::Value) -> JsResult<J> {
    super::copilot_router::require_token(js, &file, label, hooks)?;
    Ok(file)
}

fn read_error_body<J: Js>(js: J, [response, max_bytes, signal]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let options = js.record_static(&[("maxResponseBytes", max_bytes)])?;
    if !js.is_undefined(&signal) {
        js.set_static(&options, "signal", &signal)?;
    }
    let read = js.string("readError");
    super::copilot_bridge_http::read(js, hooks, [response, options, read])
}

fn provider_fetch<J: Js>(js: J, options: &J::Value, secrets: J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut inner = js.get_static(options, "fetch")?;
    if js.nullish(&inner) {
        inner = js.global_value("fetch")?;
    }
    let mut max_bytes = js.get_static(options, "maxErrorBodyBytes")?;
    if js.nullish(&max_bytes) {
        max_bytes = js.get_static(hooks, "DEFAULT_MAX_ERROR_BODY_BYTES")?;
    }
    let state = js.record_static(&[
        ("inner", inner),
        ("maxBytes", max_bytes),
        ("secrets", secrets),
        ("hooks", hooks.clone()),
    ])?;
    callback_with(js, &state, |js, state, args| {
        let args = args.to_vec();
        promise(js, move |scope| async move { rewrite(js, &scope, &state, args).await })
    })
}

async fn rewrite<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, args: Vec<J::Value>) -> JsResult<J> {
    let inner = js.get_static(state, "inner")?;
    let response = scope.wait_result(js.invoke(&inner, &js.undefined(), &args)).await?;
    let status = js.numeric(&js.get_static(&response, "status")?).unwrap_or_default();
    let opaque = js.text(&js.get_static(&response, "type")?).as_deref() == Some("opaqueredirect");
    if status < 400.0 || opaque || js.truthy(&js.get_static(&response, "redirected")?) {
        return Ok(response);
    }
    // A body that could not be read must not replace the status, which is the
    // more reliable signal anyway.
    let Ok(raw) = read_body(js, scope, state, (&response, &args)).await else {
        return Ok(response);
    };
    let redacted = js.call(&js.get_static(state, "secrets")?, "redact", &[raw])?;
    let code = js.get_static(&response, "status")?;
    let body = if js.numeric(&code) == Some(400.0) {
        let text = js.text(&redacted).unwrap_or_default();
        if crate::provider_copilot::editor_complaint(&text) {
            js.string(&crate::provider_copilot::editor_diagnostic(&text))
        } else {
            redacted
        }
    } else {
        redacted
    };
    let headers = js.new_instance("Headers", &[js.get_static(&response, "headers")?])?;
    // The length changed, and a stale content-length would fail the bounded read
    // that comes next.
    js.call_static(&headers, "delete", &[js.string("content-length")])?;
    let init = js.record_static(&[
        ("status", code),
        ("statusText", js.get_static(&response, "statusText")?),
        ("headers", headers),
    ])?;
    js.new_instance("Response", &[body, init])
}

async fn read_body<J: Js>(
    js: J,
    scope: &Scope<J>,
    state: &J::Value,
    (response, args): (&J::Value, &[J::Value]),
) -> JsResult<J> {
    let init = args.get(1).cloned().unwrap_or_else(|| js.undefined());
    let mut signal = js.opt_get_static(&init, "signal")?;
    if js.nullish(&signal) {
        let input = args.first().cloned().unwrap_or_else(|| js.undefined());
        signal = if js.is_instance(&input, &js.global_value("Request")?)? {
            js.get_static(&input, "signal")?
        } else {
            js.undefined()
        };
    }
    if js.type_of(&signal) == Type::Null {
        signal = js.undefined();
    }
    let hooks = js.get_static(state, "hooks")?;
    let max_bytes = js.get_static(state, "maxBytes")?;
    let read = read_error_body(js, [response.clone(), max_bytes, signal], &hooks);
    scope.wait_result(read).await
}
