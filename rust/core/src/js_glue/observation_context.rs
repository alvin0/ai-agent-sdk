use super::{Js, JsResult, Type, callback, deep_freeze, leaf_effect};
use serde_json::Value;
use std::cell::Cell;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.get_static(args, "1")?;
    match action.as_str() {
        "scope" => scope(js, input),
        "randomId" => {
            let bytes = js.get_static(args, "2")?;
            callback::call_sync(js, "randomId", || js.invoke(&input, &js.undefined(), &[bytes]))
        }
        "traceId" | "spanId" => {
            let data = if js.type_of(&input) == Type::String {
                leaf_effect::encode(js, input)?
            } else {
                Value::Null
            };
            policy(js, &action, &data)
        }
        "traceparent" | "freezeCorrelation" => correlation(js, &action, input),
        _ => Err(js.error("TypeError", "Unknown observation context operation")),
    }
}

pub(super) fn correlation<J: Js>(js: J, action: &str, input: J::Value) -> JsResult<J> {
    match action {
        "traceparent" => {
            let trace = text(js, js.get_static(&input, "traceId")?)?;
            let span = text(js, js.get_static(&input, "spanId")?)?;
            let header =
                leaf_effect::observation(js, action, &Value::Array(vec![trace, span]), |_, _| Ok(Value::Null))?;
            if let Some(plain) = header
                .as_str()
                .filter(|text| !text.contains(crate::js_json_utf16::MARKER))
            {
                return Ok(js.string(plain));
            }
            leaf_effect::decode(js, &header)
        }
        "freezeCorrelation" => {
            let output = js.object()?;
            callback::call_sync(js, "enumerate", || {
                js.spread(&output, input)?;
                Ok(js.undefined())
            })?;
            deep_freeze::freeze(js, output)
        }
        _ => Err(js.error("TypeError", "Unknown observation context operation")),
    }
}

fn text<J: Js>(js: J, input: J::Value) -> JsResult<J, Value> {
    if let Some(text) = js.text(&input)
        && !text.contains(['\u{fffd}', crate::js_json_utf16::MARKER])
    {
        return Ok(Value::String(text));
    }
    leaf_effect::encode(js, js.global_call("String", &[input])?)
}

fn policy<J: Js>(js: J, action: &str, input: &Value) -> JsResult<J> {
    let value = leaf_effect::observation(js, action, input, |_, _| Ok(Value::Null))?;
    leaf_effect::decode(js, &value)
}

fn scope<J: Js>(js: J, clock: J::Value) -> JsResult<J> {
    let origin = clock_now(js, &clock)?;
    let next = Cell::new(1_u64);
    let sequence = js.function(move |_| {
        let value = next.get();
        if value > crate::observation::MAX_SAFE_INTEGER {
            return Err(js.error("RangeError", "observation sequence exhausted"));
        }
        next.set(value + 1);
        // The scope counter is bounded to JavaScript's exact integer range.
        Ok(js.number(value as f64))
    })?;
    let elapsed = callback::bind_callback(js, &clock, move |[clock, _, _]| {
        Ok(js.number((clock_now(js, &clock)? - origin).max(0.0)))
    })?;
    leaf_effect::freeze(
        js,
        js.record_static(&[("nextSequence", sequence), ("monotonicMs", elapsed)])?,
    )
}

fn clock_now<J: Js>(js: J, clock: &J::Value) -> JsResult<J, f64> {
    let value = js.invoke(clock, &js.undefined(), &[])?;
    if let Some(number) = js.numeric(&value).filter(|value| value.is_finite()) {
        return Ok(number);
    }
    Ok(leaf_effect::encode(js, value)?.as_f64().unwrap_or_default())
}
