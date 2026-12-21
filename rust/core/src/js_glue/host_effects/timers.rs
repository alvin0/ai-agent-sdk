use super::{Js, JsResult, promise};
#[cfg(any(feature = "decision", feature = "companion-mcp"))]
use crate::js_glue::promise::{Deferred, settle};
use crate::js_glue::{callback::bind_callback, promise::Scope};

const MAX_DELAY: f64 = 2_147_483_647.0;

pub(super) fn cancel_callback<J: Js>(js: J, delay: J::Value, callback: J::Value, unref: bool) -> JsResult<J> {
    let timer = start(js, delay, callback, unref)?;
    bind_callback(js, &timer, move |[timer, _, _]| {
        js.clear_timer(timer)?;
        Ok(js.undefined())
    })
}

fn start<J: Js>(js: J, delay: J::Value, callback: J::Value, unref: bool) -> JsResult<J> {
    let timer = js.global_call("setTimeout", &[callback, delay])?;
    if unref {
        js.opt_call(&timer, "unref", &[])?;
    }
    Ok(timer)
}

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    let value = js.call(&js.global_value("performance")?, "now", &[])?;
    Ok(js.numeric(&value).unwrap_or(f64::NAN))
}

pub(super) fn sleep_with<J: Js>(js: J, ms: J::Value, wait: J::Value, clock: J::Value) -> JsResult<J> {
    let signal = js.get_static(&clock, "0")?;
    let unref = js.get_static(&clock, "1")?;
    promise(js, |job| async move {
        sleep_loop(js, &job, ms, [wait, signal, unref]).await
    })
}

pub(in crate::js_glue) async fn sleep_loop<J: Js>(
    js: J,
    job: &Scope<J>,
    ms: J::Value,
    [wait, signal, unref]: [J::Value; 3],
) -> JsResult<J> {
    // A bounded Sleep effect completes with its one host timer. Comparing
    // sub-millisecond clocks after a timer fires can incorrectly arm a second
    // timer (Node truncates delay to whole milliseconds). Only oversized
    // delays need a monotonic deadline to split them across platform timers.
    let mut remaining = match js.numeric(&ms) {
        Some(delay) => delay,
        None => js.numeric(&js.global_call("Number", &[ms])?).unwrap_or(f64::NAN),
    };
    let deadline = if remaining > MAX_DELAY {
        Some(now(js)? + remaining)
    } else {
        None
    };
    loop {
        if js.truthy(&js.get(&signal, "aborted")?) {
            return Err(js.throw(js.get(&signal, "reason")?));
        }
        let delay = if remaining.is_nan() {
            remaining
        } else {
            remaining.min(MAX_DELAY)
        };
        job.wait_result(js.invoke(
            &wait,
            &js.undefined(),
            &[js.number(delay), signal.clone(), unref.clone()],
        ))
        .await?;
        let Some(deadline) = deadline else {
            return Ok(js.undefined());
        };
        remaining = deadline - now(js)?;
        if remaining.is_nan() || remaining <= 0.0 {
            return Ok(js.undefined());
        }
    }
}

#[cfg(any(feature = "decision", feature = "companion-mcp"))]
pub(in crate::js_glue) fn sleep_once<J: Js>(js: J, ms: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&signal, "aborted")?) {
        let pending = Deferred::new(js)?;
        settle(
            js,
            &pending.resolve,
            &pending.reject,
            Err(js.throw(js.get(&signal, "reason")?)),
        );
        return Ok(pending.promise);
    }
    step(js, js.numeric(&ms).unwrap_or(f64::NAN), &signal, false)
}

#[cfg(any(feature = "decision", feature = "companion-mcp"))]
fn step<J: Js>(js: J, delay: f64, signal: &J::Value, unref: bool) -> JsResult<J> {
    let pending = Deferred::new(js)?;
    let state = js.record(&[
        ("signal", signal.clone()),
        ("resolve", pending.resolve),
        ("reject", pending.reject),
    ])?;
    let abort = bind_callback(js, &state, move |[state, _, _]| finish(js, &state, true))?;
    let elapsed = bind_callback(js, &state, move |[state, _, _]| finish(js, &state, false))?;
    let timer = start(js, js.number(delay), elapsed, unref)?;
    js.set(&state, "timer", &timer)?;
    js.set(&state, "abort", &abort)?;
    if let Err(error) = js.listen(signal, &abort) {
        js.clear_timer(timer)?;
        return Err(error);
    }
    Ok(pending.promise)
}

#[cfg(any(feature = "decision", feature = "companion-mcp"))]
fn finish<J: Js>(js: J, state: &J::Value, abort: bool) -> JsResult<J> {
    let handler = js.get(state, "abort")?;
    if js.is_undefined(&handler) {
        return Ok(js.undefined());
    }
    let signal = js.get(state, "signal")?;
    let timer = js.get(state, "timer")?;
    let resolve = js.get(state, "resolve")?;
    let reject = js.get(state, "reject")?;
    for field in ["signal", "timer", "resolve", "reject", "abort"] {
        js.set(state, field, &js.undefined())?;
    }
    let result = cleanup(js, &signal, (handler, timer), abort);
    settle(js, &resolve, &reject, result);
    Ok(js.undefined())
}

#[cfg(any(feature = "decision", feature = "companion-mcp"))]
fn cleanup<J: Js>(js: J, signal: &J::Value, (handler, timer): (J::Value, J::Value), abort: bool) -> JsResult<J> {
    js.unlisten(signal, &handler)?;
    if abort {
        js.clear_timer(timer)?;
        Err(js.throw(js.get(signal, "reason")?))
    } else {
        Ok(js.undefined())
    }
}
