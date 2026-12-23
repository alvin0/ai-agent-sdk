//! The turn work clock: charges work time while excluding intervals spent solely waiting for a person.

use super::super::{Js, JsResult, callback::callback_with};

fn now<J: Js>(js: J) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.call_static(&js.global_value("Date")?, "now", &[])?)
        .unwrap_or(f64::NAN))
}

fn number<J: Js>(js: J, state: &J::Value, key: &str) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get(state, key)?).unwrap_or(f64::NAN))
}

/// `createTurnClock()`: `{ toolActivity, timeSpent }`.
pub(super) fn clock<J: Js>(js: J) -> JsResult<J> {
    let state = js.record_static(&[
        ("startedMs", js.number(now(js)?)),
        ("personWaitMs", js.number(0.0)),
        ("waitingSince", js.undefined()),
        ("personCalls", js.number(0.0)),
        ("workCalls", js.number(0.0)),
    ])?;
    let activity = callback_with(js, &state, |js, state, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        let at = now(js)?;
        let since = js.get_static(&state, "waitingSince")?;
        if !js.is_undefined(&since) {
            let waited = number(js, &state, "personWaitMs")? + (at - js.numeric(&since).unwrap_or(f64::NAN));
            js.set_static(&state, "personWaitMs", &js.number(waited))?;
        }
        let step = if js.truthy(&arg(1)) { 1.0 } else { -1.0 };
        let counter = if js.truthy(&arg(0)) { "personCalls" } else { "workCalls" };
        js.set(&state, counter, &js.number(number(js, &state, counter)? + step))?;
        let waiting = number(js, &state, "personCalls")? > 0.0 && number(js, &state, "workCalls")? == 0.0;
        js.set_static(
            &state,
            "waitingSince",
            &if waiting { js.number(at) } else { js.undefined() },
        )?;
        Ok(js.undefined())
    })?;
    let spent = callback_with(js, &state, |js, state, _| {
        let at = now(js)?;
        let since = js.get_static(&state, "waitingSince")?;
        let waiting = if js.is_undefined(&since) {
            0.0
        } else {
            at - js.numeric(&since).unwrap_or(f64::NAN)
        };
        let spent = at - number(js, &state, "startedMs")? - number(js, &state, "personWaitMs")? - waiting;
        Ok(js.number(spent))
    })?;
    js.record_static(&[("toolActivity", activity), ("timeSpent", spent)])
}
