use super::*;
use crate::run_engine::host_plan::lifetimes::{cleanup, settlement, tool_wave};

fn abort<J: Js>(js: J, scope: &J::Value, reason: J::Value) -> JsResult<J> {
    js.call_static(&js.get_object_static(scope, "controller")?, "abort", &[reason])
}

pub(super) fn drain<J: Js>(js: J, [state, receipt, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let handles = js.get_object_static(&state, "handles")?;
    let scope = js.call_static(&handles, "scope", &[])?;
    let scoped = !js.is_undefined(&scope);
    let tasks = js.get_object_static(&handles, "inFlightTools")?;
    let pending = js.truthy(&js.get_object_static(&tasks, "size")?);
    let signal = if scoped {
        js.get_object_static(&scope, "signal")?
    } else {
        js.get_object_static(&handles, "signal")?
    };
    let aborted = scoped && js.truthy(&js.get_object_static(&signal, "aborted")?);
    let fault = !js.is_undefined(&receipt) && matches(js, &receipt, "kind", label("/callbacks/fault"))?;
    let action = if js.is_undefined(&receipt) {
        cleanup([pending, scoped, aborted])
    } else {
        settlement([fault, scoped, aborted, pending])
    };
    if matches!(action, "cancel" | "cancelAndDrain") {
        let errors = js.get_object_static(&handles, "errors")?;
        let reason = if fault {
            at(js, &errors, &js.get_object_static(&receipt, "error")?)?
        } else {
            js.call_static(&errors, "at", &[js.number(-1.)])?
        };
        abort(js, &scope, reason)?;
    }
    if matches!(action, "drain" | "cancelAndDrain") {
        return js.call_static(
            &state,
            "settleTools",
            &[tasks, signal, js.get_object_static(&handles, "teardown")?],
        );
    }
    Ok(js.undefined())
}

pub(super) fn dispose<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let scope = js.call_static(&js.get_object_static(&state, "handles")?, "scope", &[])?;
    if !js.is_undefined(&scope) {
        let aborted = js.truthy(&js.get_object_static(&js.get_object_static(&scope, "signal")?, "aborted")?);
        if cleanup([false, true, aborted]) == "close" {
            abort(
                js,
                &scope,
                js.new_instance("Error", &[js.string(label("/consumerStopped"))])?,
            )?;
        }
        js.call_static(&scope, "dispose", &[])?;
    }
    Ok(js.undefined())
}

pub(super) fn publish<J: Js>(js: J, [s, slot, outcome]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let owner = js.get_object_static(&s, "owner")?;
    let handles = js.get_object_static(&owner, "handles")?;
    let programs = js.get_object_static(&handles, "programs")?;
    let key = std::slice::from_ref(&slot);
    if !js.is_undefined(&programs) {
        let closes = js.get_object_static(&programs, "closes")?;
        let close = js.call_static(&closes, "get", key)?;
        if js.truthy(&close) {
            js.call_static(&closes, "delete", key)?;
            js.call_static(&js.get_object_static(&programs, "deadlines")?, "delete", key)?;
            let mut reason = js.get_object_static(&js.get_object_static(&handles, "signal")?, "reason")?;
            if js.nullish(&reason) {
                reason = js.new_instance("Error", &[js.string(label("/programDone"))])?;
            }
            js.invoke(&close, &js.undefined(), &[reason])?;
        }
    }
    if matches(js, &outcome, "kind", "result")? {
        let meta = js.get_object_static(&js.get_object_static(&outcome, "result")?, "meta")?;
        if !js.is_undefined(&meta) {
            js.call_static(&handles, "metadata", &[slot.clone(), meta])?;
        }
    }
    js.call_static(&s, "append", &[slot, outcome.clone()])?;
    drain(js, [owner, outcome, js.undefined()])
}

pub(super) fn take_slot<J: Js>(js: J, [started, slot, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let key = std::slice::from_ref(&slot);
    let task = js.call_static(&started, "get", key)?;
    if js.is_undefined(&task) {
        return Err(js.error("Error", label("/invalidSlot")));
    }
    js.call_static(&started, "delete", key)?;
    Ok(task)
}

pub(super) fn wave<J: Js>(js: J, [timer, run, state]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    if js.is_undefined(&timer) {
        let value = js.invoke(&run, &js.undefined(), &[])?;
        return js.call_static(&state, "resume", &[value, js.get_object_static(&state, "accept")?]);
    }
    let pending = js.call_static(&timer, "read", &[run, js.get_object_static(&state, "hold")?])?;
    if js.is_instance(&pending, &live(js, "Promise")?)? {
        let finish = bind_shared(js, "tool-wave-done", &state, wave_done)?;
        return js.call_static(&pending, "then", &[finish, js.get_object_static(&state, "failed")?]);
    }
    wave_done(js, [state, pending, js.undefined()])
}

fn wave_done<J: Js>(js: J, [state, reply, _]: [J::Value; 3]) -> JsResult<J> {
    let handles = js.get_object_static(&js.get_object_static(&state, "owner")?, "handles")?;
    let action = tool_wave([
        matches(js, &reply, "kind", "settled")?,
        matches(js, &state, "kind", "toolAfter")?,
    ]);
    let key = [js.get_object_static(&state, "slot")?];
    if action != "retain" {
        js.call_static(&handles, "retireTimer", &key)?;
    }
    if action == "expirePolicy" {
        js.call_static(&handles, "forget", &key)?;
    }
    if matches!(action, "expirePolicy" | "expireReview") {
        return js.record(&[
            ("kind", js.string("toolDeadline")),
            ("id", js.get_object_static(&state, "id")?),
        ]);
    }
    js.invoke(
        &js.get_object_static(&state, "accept")?,
        &js.undefined(),
        &[js.get_object_static(&reply, "value")?],
    )
}

pub(super) fn capability<J: Js>(js: J, [value, source, owner]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&value) {
        let live = js.equal(&source, &js.get_object_static(&owner, "prepared")?);
        js.call_static(&owner, "missing", &[js.boolean(live)])
    } else {
        Ok(value)
    }
}

pub(super) fn link<J: Js>(js: J, [programs, slot, wait]: [J::Value; 3]) -> JsResult<J> {
    if !js.is_undefined(&programs) {
        let closes = js.get_object_static(&programs, "closes")?;
        if js.truthy(&js.call_static(&closes, "has", std::slice::from_ref(&slot))?) {
            js.call_static(&js.get_object_static(&programs, "deadlines")?, "set", &[slot, wait])?;
        }
    }
    Ok(js.undefined())
}
