use super::*;
use crate::run_engine::host_plan::lifetimes::{cleanup, settlement, tool_wave};

fn abort<J: Js>(js: J, scope: &J::Value, reason: J::Value) -> JsResult<J> {
    js.call_static(&js.get_object_static(scope, "controller")?, "abort", &[reason])
}

pub(in crate::js_glue) fn drain<J: Js>(js: J, [state, receipt, _]: [J::Value; 3]) -> JsResult<J> {
    let handles = js.get_object_static(&state, "leases")?;
    let scope = js.get_object_static(&handles, "scopeHandle")?;
    let scoped = !js.is_undefined(&scope);
    let tasks = js.get_object_static(&handles, "inFlightTools")?;
    let pending = js.truthy(&js.get_object_static(&tasks, "size")?);
    let signal = if scoped {
        js.get_object_static(&scope, "signal")?
    } else {
        js.get_object_static(&handles, "signal")?
    };
    let aborted = scoped && js.truthy(&js.get_object_static(&signal, "aborted")?);
    // An ordinary failure is a result. Only a fatal one stops the siblings.
    let fault = !js.is_undefined(&receipt)
        && matches(js, &receipt, "kind", label("/callbacks/fault"))?
        && reply::fatal(js, &receipt)?;
    let action = if js.is_undefined(&receipt) {
        cleanup([pending, scoped, aborted])
    } else {
        settlement([fault, scoped, aborted, pending])
    };
    if matches!(action, "cancel" | "cancelAndDrain") {
        let errors = js.get_object_static(&state, "errors")?;
        let reason = if fault {
            at(js, &errors, &js.get_object_static(&receipt, "error")?)?
        } else {
            js.call_static(&errors, "at", &[js.number(-1.)])?
        };
        abort(js, &scope, reason)?;
    }
    if matches!(action, "drain" | "cancelAndDrain") {
        return js.call_static(
            &js.get_object_static(&state, "host")?,
            "settleTools",
            &[tasks, signal, js.get_object_static(&state, "batchTeardown")?],
        );
    }
    Ok(js.undefined())
}

/// An error ends the batch. The calls that still run hear its reason.
pub(in crate::js_glue) fn cut<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let scope = js.get_object_static(&js.get_object_static(state, "leases")?, "scopeHandle")?;
    if js.is_undefined(&scope) || js.truthy(&js.get_object_static(&js.get_object_static(&scope, "signal")?, "aborted")?)
    {
        return Ok(());
    }
    let errors = js.get_object_static(state, "errors")?;
    abort(js, &scope, js.call_static(&errors, "at", &[js.number(-1.)])?)?;
    Ok(())
}

pub(in crate::js_glue) fn dispose<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let scope = js.call_static(&js.get_object_static(&state, "leases")?, "scope", &[])?;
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

/// Close the program of this slot. Returns the nested call that still runs, if there is one.
pub(in crate::js_glue) fn close_program<J: Js>(js: J, handles: &J::Value, slot: &J::Value) -> JsResult<J> {
    let programs = js.get_object_static(handles, "programs")?;
    if js.is_undefined(&programs) {
        return Ok(programs);
    }
    let key = std::slice::from_ref(slot);
    let closes = js.get_object_static(&programs, "closes")?;
    let close = js.call_static(&closes, "get", key)?;
    if !js.truthy(&close) {
        return Ok(js.undefined());
    }
    js.call_static(&closes, "delete", key)?;
    js.call_static(&js.get_object_static(&programs, "deadlines")?, "delete", key)?;
    let mut reason = js.get_object_static(&js.get_object_static(handles, "signal")?, "reason")?;
    if js.nullish(&reason) {
        reason = js.new_instance("Error", &[js.string(label("/programDone"))])?;
    }
    js.invoke(&close, &js.undefined(), &[reason])
}

pub(in crate::js_glue) fn publish<J: Js>(js: J, [s, slot, outcome]: [J::Value; 3]) -> JsResult<J> {
    let owner = js.get_object_static(&s, "owner")?;
    let handles = js.get_object_static(&owner, "leases")?;
    close_program(js, &handles, &slot)?;
    let kind = js.get_object_static(&outcome, "kind")?;
    if js.equal(&kind, &js.string("returned")) {
        let id = leases::dispatch(js, handles.clone(), "current", std::slice::from_ref(&slot))?;
        if !js.nullish(&id) {
            let cap = leases::dispatch(js, handles.clone(), "capability", &[id])?;
            js.set_static(&cap, "reviewResult", &js.get_static(&outcome, "result")?)?;
        }
    } else if js.equal(&kind, &js.string("result")) {
        let meta = js.get_object_static(&js.get_object_static(&outcome, "result")?, "meta")?;
        if !js.is_undefined(&meta) {
            let key = std::slice::from_ref(&slot);
            let id = leases::dispatch(js, handles.clone(), "current", key)?;
            if !js.nullish(&id) {
                let cap = leases::dispatch(js, handles, "capability", &[id])?;
                js.set_static(&cap, "metadata", &meta)?;
            }
        }
    }
    let row = js.record_static(&[("slot", slot), ("outcome", outcome.clone())])?;
    js.call_static(&js.get_object_static(&s, "results")?, "push", &[row])?;
    drain(js, [owner, outcome, js.undefined()])
}

/// The body of a started call, or its result.
pub(in crate::js_glue) fn started_slot<J: Js>(js: J, started: &J::Value, slot: &J::Value) -> JsResult<J> {
    let task = js.call_static(started, "get", std::slice::from_ref(slot))?;
    if js.is_undefined(&task) {
        return Err(js.error("Error", label("/invalidSlot")));
    }
    Ok(task)
}

pub(in crate::js_glue) fn wave<J: Js>(js: J, [timer, run, state]: [J::Value; 3]) -> JsResult<J> {
    let review = matches(js, &state, "kind", "toolAfter")?;
    let stage = js.string(if review { "finalization" } else { "authorization" });
    let pending = js.call_static(&timer, "read", &[run, js.get_object_static(&state, "hold")?, stage])?;
    if js.is_instance(&pending, &live(js, "Promise")?)? {
        let finish = bind_shared(js, "tool-wave-done", &state, wave_done)?;
        return js.call_static(&pending, "then", &[finish, js.get_object_static(&state, "failed")?]);
    }
    wave_done(js, [state, pending, js.undefined()])
}

fn wave_done<J: Js>(js: J, [state, reply, _]: [J::Value; 3]) -> JsResult<J> {
    let handles = js.get_object_static(&js.get_object_static(&state, "owner")?, "leases")?;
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
        return js.record_static(&[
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

pub(in crate::js_glue) fn capability<J: Js>(js: J, [value, source, owner]: [J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(&value) {
        let live = js.equal(&source, &js.get_object_static(&owner, "prepared")?);
        js.call_static(&owner, "missing", &[js.boolean(live)])
    } else {
        Ok(value)
    }
}

pub(in crate::js_glue) fn link<J: Js>(js: J, [programs, slot, wait]: [J::Value; 3]) -> JsResult<J> {
    if !js.is_undefined(&programs) {
        let closes = js.get_object_static(&programs, "closes")?;
        if js.truthy(&js.call_static(&closes, "has", std::slice::from_ref(&slot))?) {
            js.call_static(&js.get_object_static(&programs, "deadlines")?, "set", &[slot, wait])?;
        }
    }
    Ok(js.undefined())
}
