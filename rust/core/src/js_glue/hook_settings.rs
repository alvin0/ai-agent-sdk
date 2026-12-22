//! Hook settings files. The settings policy parses and validates the files;
//! this glue supplies Node facts and builds the configured handlers.
use super::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn load<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let process = js.get(&hooks, "process")?;
    let project = js.get(&options, "projectDir")?;
    let base = if js.nullish(&project) {
        js.call(&process, "cwd", &[])?
    } else {
        project
    };
    let project_dir = js.call(&hooks, "resolve", &[base])?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options.clone()),
        ("expressions", js.array(&[])?),
        ("projectDir", project_dir.clone()),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, value]| {
        guarded(js, &state, &kind, value)
    })?;
    let input = js.record(&[
        ("files", js.get(&options, "files")?),
        ("projectDir", project_dir),
        (
            "windows",
            js.boolean(js.equal(&js.get(&process, "platform")?, &js.string("win32"))),
        ),
        ("events", js.get(&hooks, "HOOK_EVENT_NAMES")?),
    ])?;
    let rows = js.call(&hooks, "policy", &[js.string("settings"), input, effect])?;
    let config = js.object()?;
    for row in js.elements(&rows)? {
        register(js, &state, &config, &row)?;
    }
    Ok(config)
}

/// Matcher, URL and header effects report a failure as data for the policy to diagnose.
fn guarded<J: Js>(js: J, state: &J::Value, kind: &J::Value, value: J::Value) -> JsResult<J> {
    let kind = js.text(kind).unwrap_or_default();
    let result = effect(js, state, &kind, value);
    if matches!(kind.as_str(), "matcher" | "url" | "headers")
        && let Err(error) = result
    {
        let error = js.caught(error)?;
        return js.record(&[("error", js.get(&error, "message")?)]);
    }
    result
}

/// Build one configured handler and append it to its event's registrations.
fn register<J: Js>(js: J, state: &J::Value, config: &J::Value, row: &J::Value) -> JsResult<J, ()> {
    let hooks = js.get(state, "hooks")?;
    let event = js.get(row, "event")?;
    let common = js.get(row, "common")?;
    let transport = js.get(row, "transport")?;
    let io = js.record(&[("projectDir", js.get(state, "projectDir")?)])?;
    let timeout = js.get(&common, "timeoutMs")?;
    if !js.is_undefined(&timeout) {
        js.define(&io, "timeoutMs", &timeout)?;
    }
    let scope = js.record(&[
        ("options", js.get(state, "options")?),
        ("event", event.clone()),
        ("file", js.get(row, "file")?),
    ])?;
    let report = bind_callback(js, &scope, move |[scope, value, _]| diagnostic(js, &scope, value))?;
    js.define(&io, "onDiagnostic", &report)?;
    let handler_options = js.object()?;
    js.spread(&handler_options, transport.clone())?;
    js.spread(&handler_options, io)?;
    let handler = if js.has(&transport, "url")? {
        let url = js.new_instance("URL", &[js.get(&transport, "url")?])?;
        js.set(&handler_options, "url", &url)?;
        super::hook_http::create(js, handler_options, js.boolean(true), hooks)?
    } else {
        js.call(&hooks, "commandHook", &[handler_options])?
    };
    let matcher = js.get(&common, "matcher")?;
    let matcher = if js.type_of(&matcher) == Type::Number {
        let index = js.text(&js.global_call("String", &[matcher])?).unwrap_or_default();
        js.get(&js.get(state, "expressions")?, &index)?
    } else {
        matcher
    };
    let registration = js.object()?;
    js.spread(&registration, common)?;
    js.set(&registration, "matcher", &matcher)?;
    js.set(&registration, "handler", &handler)?;
    let key = js.text(&event).unwrap_or_default();
    let mut list = js.get(config, &key)?;
    if js.nullish(&list) {
        list = js.array(&[])?;
        js.set(config, &key, &list)?;
    }
    js.call(&list, "push", &[registration])?;
    Ok(())
}

/// Report a diagnostic with the event and file it came from.
fn diagnostic<J: Js>(js: J, scope: &J::Value, value: J::Value) -> JsResult<J> {
    let listener = js.get(&js.get(scope, "options")?, "onDiagnostic")?;
    if js.nullish(&listener) {
        return Ok(js.undefined());
    }
    let report = js.object()?;
    js.spread(&report, value)?;
    js.set(&report, "event", &js.get(scope, "event")?)?;
    js.set(&report, "file", &js.get(scope, "file")?)?;
    js.invoke(&listener, &js.undefined(), &[report])
}

fn effect<J: Js>(js: J, state: &J::Value, kind: &str, value: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let failure = |file: &J::Value, cause: Option<J::Value>| -> JsResult<J> {
        let class = js.get(&hooks, "HookHandlerError")?;
        let message = js.global_call("String", std::slice::from_ref(file))?;
        let message = format!(
            "Could not read hook settings from {}",
            js.text(&message).unwrap_or_default()
        );
        let cause = match cause {
            Some(cause) => cause,
            None => js.construct(&class, &[js.string("Settings must be a JSON object")])?,
        };
        let detail = js.record(&[("cause", cause)])?;
        Err(js.throw(js.construct(&class, &[js.string(&message), detail])?))
    };
    match kind {
        "resolve" => js.invoke(&js.get(&hooks, "resolve")?, &js.undefined(), &js.elements(&value)?),
        "read" => match js.call(&hooks, "readFileSync", &[value.clone(), js.string("utf8")]) {
            Ok(text) => Ok(text),
            Err(error) => failure(&value, Some(js.caught(error)?)),
        },
        "malformed" => failure(&value, None),
        "diagnostic" => {
            let listener = js.get(&js.get(state, "options")?, "onDiagnostic")?;
            if js.nullish(&listener) {
                return Ok(js.undefined());
            }
            js.invoke(&listener, &js.undefined(), &[value])
        }
        "matcher" => {
            let regex = js.new_instance("RegExp", &[value])?;
            let count = js.call(&js.get(state, "expressions")?, "push", std::slice::from_ref(&regex))?;
            let index = js.number(js.numeric(&count).unwrap_or(0.0) - 1.0);
            js.record(&[("value", index), ("identity", js.global_call("String", &[regex])?)])
        }
        "url" => {
            let url = js.new_instance("URL", &[value])?;
            js.set(&url, "hash", &js.string(""))?;
            js.record(&[("href", js.get(&url, "href")?), ("protocol", js.get(&url, "protocol")?)])
        }
        "headers" => {
            let headers = js.new_instance("Headers", &[])?;
            let entries = js.call(&js.global_value("Object")?, "entries", &[value])?;
            for pair in js.elements(&entries)? {
                js.call(&headers, "set", &[js.get(&pair, "0")?, js.get(&pair, "1")?])?;
            }
            js.call(&headers, "delete", &[js.string("content-type")])?;
            let plain = js.call(&js.global_value("Object")?, "fromEntries", &[headers])?;
            js.record(&[("headers", plain)])
        }
        _ => Ok(js.undefined()),
    }
}
