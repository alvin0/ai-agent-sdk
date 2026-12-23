//! One turn hook under its deadline and the run's cancellation signal.
use super::{Js, JsResult, live, matches};
use crate::js_glue::{callback::member, promise::promise};

/// A host timer reads a longer delay as an immediate one.
const LONGEST_DELAY: f64 = 2_147_483_647.0;

pub(super) fn timed<J: Js>(js: J, [host, input, _]: [J::Value; 3]) -> JsResult<J> {
    promise(js, move |job| async move {
        let (reply, state) = open(js, host, &input)?;
        drop(input);
        // A replaced `Promise` can reject the race. Always close the deadline.
        let (state, reply) = job.settle_bound(reply, state).await;
        let step = reply
            .and_then(|reply| result(js, &state, &reply))
            .and_then(|step| match step {
                Reply::Done(value) => Ok((true, value)),
                Reply::Late(limit) => {
                    let result = js.get_static(&state, "result")?;
                    Ok((
                        false,
                        js.call_static(&js.get_static(&state, "host")?, "settlesWithin", &[result, limit])?,
                    ))
                }
            });
        let (state, outcome) = match step {
            Ok((false, settled)) => {
                let (state, settled) = job.settle_bound(settled, state).await;
                let failure = settled.and_then(|settled| expired(js, &state, &settled));
                (state, failure)
            }
            Ok((true, value)) => (state, Ok(value)),
            Err(error) => (state, Err(error)),
        };
        js.call_static(&js.get_static(&state, "deadline")?, "close", &[])?;
        outcome
    })
}

/// Start the hook. Return its race with the cancellation, and the shared state.
fn open<J: Js>(js: J, host: J::Value, input: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let [parent, timing, invoke] = js.read_slots(input, ["0", "1", "2"])?;
    let reason = js.construct(
        &live(js, "DOMException")?,
        &[
            js.string("The operation was aborted due to timeout"),
            js.string("TimeoutError"),
        ],
    )?;
    let limit = js.get_static(&timing, "timeoutMs")?;
    let deadline = js.call_static(&host, "timedScope", &[parent.clone(), limit, reason])?;
    let started = start(js, &deadline, &invoke).and_then(|(race, result)| {
        let state = js.record_static(&[
            ("host", host),
            ("deadline", deadline.clone()),
            ("timing", timing),
            ("parent", parent),
            ("result", result),
        ])?;
        Ok((race, state))
    });
    if started.is_err() {
        js.call_static(&deadline, "close", &[])?;
    }
    started
}

fn start<J: Js>(js: J, deadline: &J::Value, invoke: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let cancelled = js.entry("hook-cancelled", |js, _| Ok(js.string("cancelled")))?;
    let cancellation = js.call_static(deadline, "cancellation", &[cancelled])?;
    // The hook runs after the lookup of `allSettled` and before that of `race`.
    let promises = live(js, "Promise")?;
    let settle = member(js, &promises, "allSettled")?;
    let work = js.invoke(invoke, &js.undefined(), &[js.get_static(deadline, "signal")?])?;
    let result = settle(&[js.array(&[work])?])?;
    let race = js.call_static(
        &live(js, "Promise")?,
        "race",
        &[js.array(&[cancellation, result.clone()])?],
    )?;
    Ok((race, result))
}

enum Reply<V> {
    Done(V),
    /// The hook gets this long to settle after its signal aborted.
    Late(V),
}

fn result<J: Js>(js: J, state: &J::Value, reply: &J::Value) -> JsResult<J, Reply<J::Value>> {
    let signal = js.get_static(&js.get_static(state, "deadline")?, "signal")?;
    if !js.equal(reply, &js.string("cancelled")) && !js.truthy(&js.get_static(&signal, "aborted")?) {
        let settled = js.get_static(reply, "0")?;
        if matches(js, &settled, "status", "rejected")? {
            return Err(js.throw(js.get_static(&settled, "reason")?));
        }
        return Ok(Reply::Done(js.get_static(&settled, "value")?));
    }
    let limit = js.get_static(&js.get_static(state, "timing")?, "teardownMs")?;
    let endless = js.numeric(&limit).is_some_and(|value| value > LONGEST_DELAY);
    Ok(Reply::Late(if endless { js.number(1.0) } else { limit }))
}

fn expired<J: Js>(js: J, state: &J::Value, settled: &J::Value) -> JsResult<J> {
    let [host, deadline, timing, parent] = js.read_slots(state, ["host", "deadline", "timing", "parent"])?;
    let signal = js.get_static(&deadline, "signal")?;
    let class = js.get_static(&host, "StreamAbortError")?;
    let cause = js.construct(&class, &[js.get_static(&signal, "reason")?])?;
    let (method, limit) = if !js.truthy(settled) {
        ("hookTeardown", "teardownMs")
    } else if js.truthy(&js.get_static(&parent, "aborted")?) {
        return Err(js.throw(cause));
    } else {
        ("hookExpired", "timeoutMs")
    };
    let facts = [js.get_static(&timing, limit)?, js.get_static(&timing, "name")?, cause];
    Err(js.throw(js.call_static(&host, method, &facts)?))
}
