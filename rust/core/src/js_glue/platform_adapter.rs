//! The Universal platform baseline: feature capture, the monotonic clock,
//! bounded random identifiers and one-shot timers over host-supplied globals.

use std::{cell::Cell, rc::Rc};

use super::{Js, JsResult, Type, platform};
use crate::leaf::constants::{PLATFORM_MAX_RANDOM_BYTES, PLATFORM_RANDOM_ATTEMPTS};
use crate::leaf::identifier::{encode, random_id};

const RANDOM: &str = "crypto.getRandomValues";
const CLOCK: &str = "performance.now";
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.get_static(args, "1")?;
    let hooks = js.get_static(args, "2")?;
    let global = js.global()?;
    match operation.as_str() {
        "monotonicNow" => {
            let (receiver, now) = feature(js, &hooks, CLOCK, || captured(js, &global, "performance", "now"))?;
            monotonic(js, &hooks, &receiver, &now)
        }
        "randomHex" => {
            let fill = feature(js, &hooks, RANDOM, || {
                captured(js, &global, "crypto", "getRandomValues")
            })?;
            Ok(js.string(&random_hex(js, &hooks, &input, &fill)?))
        }
        "randomId" => {
            let fill = feature(js, &hooks, RANDOM, || {
                captured(js, &global, "crypto", "getRandomValues")
            })?;
            Ok(js.string(&random_id(&random_hex(js, &hooks, &js.number(16.0), &fill)?)))
        }
        "create" => create(js, hooks, if js.is_undefined(&input) { global } else { input }),
        _ => Err(js.error("TypeError", "Unknown platform adapter operation")),
    }
}

fn unsupported<J: Js>(js: J, hooks: &J::Value, name: &str) -> J::Error {
    let error = js
        .get_static(hooks, "UnsupportedRuntimeError")
        .and_then(|class| js.construct(&class, &[js.string(name)]));
    match error {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

/// `receiver[key]` read from `host[owner]`, keeping the receiver for the call.
fn captured<J: Js>(js: J, host: &J::Value, owner: &str, key: &str) -> JsResult<J, (J::Value, J::Value)> {
    let receiver = js.get(host, owner)?;
    let value = js.get(&receiver, key)?;
    Ok((receiver, value))
}

/// A required host function; any failure reading it names the missing feature.
fn feature<J: Js>(
    js: J,
    hooks: &J::Value,
    name: &str,
    read: impl FnOnce() -> JsResult<J, (J::Value, J::Value)>,
) -> JsResult<J, (J::Value, J::Value)> {
    match read() {
        Ok((receiver, value)) if js.type_of(&value) == Type::Function => Ok((receiver, value)),
        _ => Err(unsupported(js, hooks, name)),
    }
}

fn monotonic<J: Js>(js: J, hooks: &J::Value, receiver: &J::Value, now: &J::Value) -> JsResult<J> {
    let value = js
        .invoke(now, receiver, &[])
        .map_err(|_| unsupported(js, hooks, CLOCK))?;
    let valid =
        js.type_of(&value) == Type::Number && js.numeric(&value).is_some_and(|now| now.is_finite() && now >= 0.0);
    if valid {
        Ok(value)
    } else {
        Err(unsupported(js, hooks, CLOCK))
    }
}

/// The byte count, when it is a safe integer within the platform bound.
fn random_size<J: Js>(js: J, bytes: &J::Value) -> Option<u32> {
    if js.type_of(bytes) != Type::Number {
        return None;
    }
    let bytes = js.numeric(bytes)?;
    let safe = bytes.is_finite() && bytes.fract() == 0.0 && bytes.abs() <= MAX_SAFE_INTEGER;
    if !safe || bytes < 1.0 || bytes > f64::from(PLATFORM_MAX_RANDOM_BYTES) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded by PLATFORM_MAX_RANDOM_BYTES"
    )]
    let bytes = bytes as u32;
    Some(bytes)
}

/// Lowercase hex of host random bytes, retrying an all-zero draw a bounded number of times.
fn random_hex<J: Js>(
    js: J,
    hooks: &J::Value,
    bytes: &J::Value,
    (receiver, fill): &(J::Value, J::Value),
) -> JsResult<J, String> {
    let Some(size) = random_size(js, bytes) else {
        return Err(js.error("RangeError", "Random identifier size exceeds its bound"));
    };
    for _ in 0..PLATFORM_RANDOM_ATTEMPTS {
        let values = js.new_instance("Uint8Array", &[js.number(f64::from(size))])?;
        js.invoke(fill, receiver, std::slice::from_ref(&values))
            .map_err(|_| unsupported(js, hooks, RANDOM))?;
        let data = js.copy_bytes(&values)?;
        if data.iter().any(|&byte| byte != 0) {
            return Ok(encode(&data));
        }
    }
    Err(unsupported(js, hooks, RANDOM))
}

/// Capture the Universal baseline from `host` without constructing resources.
fn create<J: Js>(js: J, hooks: J::Value, host: J::Value) -> JsResult<J> {
    let read = |key: &str| -> JsResult<J, (J::Value, J::Value)> { Ok((host.clone(), js.get(&host, key)?)) };
    let signal = |key: &str| -> JsResult<J, (J::Value, J::Value)> {
        let class = js.get(&host, "AbortSignal")?;
        Ok((class.clone(), js.get(&class, key)?))
    };
    let (_, controller) = feature(js, &hooks, "AbortController", || read("AbortController"))?;
    feature(js, &hooks, "AbortSignal.any", || signal("any"))?;
    feature(js, &hooks, "AbortSignal.timeout", || signal("timeout"))?;
    for name in ["DOMException", "ReadableStream", "TextDecoder", "TextEncoder", "URL"] {
        feature(js, &hooks, name, || read(name))?;
    }
    let random = feature(js, &hooks, RANDOM, || captured(js, &host, "crypto", "getRandomValues"))?;
    let clock = feature(js, &hooks, CLOCK, || captured(js, &host, "performance", "now"))?;
    feature(js, &hooks, "structuredClone", || read("structuredClone"))?;
    let (_, schedule) = feature(js, &hooks, "timers", || read("setTimeout"))?;
    let (_, cancel) = feature(js, &hooks, "timers", || read("clearTimeout"))?;
    let wall = js.get_static(&js.global_value("Date")?, "now")?;
    let platform = js.record(&[
        ("monotonicNow", {
            let hooks = hooks.clone();
            js.function(move |_| monotonic(js, &hooks, &clock.0, &clock.1))?
        }),
        ("wallNow", js.function(move |_| js.invoke(&wall, &js.undefined(), &[]))?),
        ("randomHex", {
            let hooks = hooks.clone();
            js.function(move |[bytes, _, _]| Ok(js.string(&random_hex(js, &hooks, &bytes, &random)?)))?
        }),
        ("controller", js.function(move |_| js.construct(&controller, &[]))?),
        ("after", {
            let host = host.clone();
            js.function(move |[milliseconds, callback, _]| {
                after(js, (&host, &schedule, &cancel), milliseconds, callback)
            })?
        }),
    ])?;
    js.call(&js.global_value("Object")?, "freeze", &[platform])
}

/// Run `callback` once after `milliseconds`; the returned function cancels it.
fn after<J: Js>(
    js: J,
    (host, schedule, cancel): (&J::Value, &J::Value, &J::Value),
    milliseconds: J::Value,
    callback: J::Value,
) -> JsResult<J> {
    platform::timeout(js, &milliseconds, true)?;
    let active = Rc::new(Cell::new(true));
    let fire = {
        let active = Rc::clone(&active);
        js.function(move |_| {
            if active.replace(false) {
                js.invoke(&callback, &js.undefined(), &[])?;
            }
            Ok(js.undefined())
        })?
    };
    let handle = js.invoke(schedule, host, &[fire, milliseconds])?;
    let (host, cancel) = (host.clone(), cancel.clone());
    js.function(move |_| {
        if active.replace(false) {
            js.invoke(&cancel, &host, std::slice::from_ref(&handle))?;
        }
        Ok(js.undefined())
    })
}
