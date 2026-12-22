use super::{Js, JsResult, capture_effects_with, scalar, session_config::hook};
use crate::composition::credential_definition::Kind;
use crate::composition::facade_constants::CREDENTIAL_CAPABILITY_API_VERSION;
use crate::js_glue::{callback::callback_with, session::freeze};
use serde_json::Value;

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let input = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let kind = Kind::new(&operation);
    let result = capture_definition(js, &input, &hooks, &kind);
    match result {
        Ok(definition) => Ok(definition),
        Err(_) => {
            let fault = kind.fault();
            let fact = |key| js.string(fault.get(key).and_then(Value::as_str).unwrap_or_default());
            let error = js.construct(&js.get(&hooks, "AgentSdkError")?, &[fact("message"), fact("code")])?;
            Err(js.throw(error))
        }
    }
}

fn capture_definition<J: Js>(js: J, input: &J::Value, hooks: &J::Value, kind: &Kind) -> JsResult<J> {
    let definition = js.record_static(&[
        ("kind", js.string(kind.name())),
        ("apiVersion", js.number(f64::from(CREDENTIAL_CAPABILITY_API_VERSION))),
    ])?;
    let mut source = js.undefined();
    capture_effects_with::<J>(
        |host| crate::composition::dispatch(kind.operation(), &Value::Null, host),
        |effect, payload| {
            let name = payload.as_str().unwrap_or_default();
            match effect {
                "object" => {
                    source = hook(js, hooks, "objectValue", std::slice::from_ref(input))?;
                    Ok(Value::Null)
                }
                "field" => {
                    let value = hook(js, hooks, "ownData", &[source.clone(), js.string(name)])?;
                    let fact = scalar(js, value.clone())?;
                    js.define(&definition, name, &value)?;
                    Ok(fact)
                }
                "method" => {
                    let value = hook(js, hooks, "capturedMethod", &[source.clone(), js.string(name)])?;
                    let method = operation_method(js, hooks, name, value)?;
                    js.define(&definition, name, &method)?;
                    Ok(Value::Null)
                }
                _ => Err(js.error("TypeError", "Unknown credential definition effect")),
            }
        },
        |_| js.error("TypeError", "Invalid credential definition"),
    )?;
    freeze(js, definition)
}

fn operation_method<J: Js>(js: J, hooks: &J::Value, name: &str, method: J::Value) -> JsResult<J> {
    let commit = name == "commit";
    let runner = if name == "resolve" {
        "runCoreCapabilityMaybeAsync"
    } else {
        "runCoreCapabilityAsync"
    };
    let state = js.record_static(&[
        ("method", method),
        ("name", js.string(name)),
        ("runner", js.get(hooks, runner)?),
    ])?;
    callback_with(js, &state, move |js, state, args| {
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let options = arg(usize::from(commit));
        let logger = js.get_static(&options, "logger")?;
        let operation = js.record_static(&[
            ("family", js.string("core-credential")),
            ("name", js.get_static(&state, "name")?),
        ])?;
        let signal = js.get_static(&options, "signal")?;
        let call_args = if commit {
            js.array(&[arg(0), options])?
        } else {
            js.array(&[options])?
        };
        let call_state = js.array(&[js.get_static(&state, "method")?, call_args])?;
        let invoke = callback_with(js, &call_state, |js, state, _| {
            let args = js.elements(&js.get(&state, "1")?)?;
            js.invoke(&js.get(&state, "0")?, &js.undefined(), &args)
        })?;
        js.invoke(
            &js.get_static(&state, "runner")?,
            &js.undefined(),
            &[logger, operation, signal, invoke],
        )
    })
}
