//! Detached continuations share the owner's request namespace and mailbox.
use super::*;
use crate::js_glue::{iterable::for_each, promise::promise};

pub(super) fn close<J: Js>(js: J, [owner, reason, _]: [J::Value; 3]) -> JsResult<J> {
    js.set_static(&owner, "closed", &js.record_static(&[("reason", reason.clone())])?)?;
    let [timed, mailbox, waiting] = js.read_slots(&owner, ["timed", "mailbox", "waiting"])?;
    for_each(js, &js.call_static(&timed, "values", &[])?, |work| {
        js.call_static(&work, "cancel", &[]).map(drop)
    })?;
    js.call_static(&timed, "clear", &[])?;
    js.call_static(&mailbox, "close", &[])?;
    for_each(js, &js.call_static(&waiting, "values", &[])?, |waiter| {
        js.call_static(&waiter, "reject", std::slice::from_ref(&reason))
            .map(drop)
    })?;
    js.call_static(&waiting, "clear", &[])?;
    Ok(js.undefined())
}

fn wave<J: Js>(js: J, owner: &J::Value, actions: &J::Value) -> JsResult<J, ()> {
    let timed = js.get_static(owner, "timed")?;
    for_each(js, actions, |action| {
        let get = js.get_static(&timed, "get")?;
        let work = js.invoke(&get, &timed, &[js.get_static(&action, "slot")?])?;
        around::dispatch(js, [owner.clone(), action, work]).map(drop)
    })
}

pub(super) fn perform<J: Js>(js: J, [owner, actions, _]: [J::Value; 3]) -> JsResult<J> {
    wave(js, &owner, &actions)?;
    js.call_static(&js.get_static(&owner, "mailbox")?, "take", &[])
}

pub(super) fn finish<J: Js>(js: J, [owner, handle, task]: [J::Value; 3]) -> JsResult<J> {
    // Root all values that survive a mailbox wait.
    let state = js.record_static(&[("owner", owner), ("handle", handle), ("task", task)])?;
    let owner = js.get_static(&state, "owner")?;
    let handle = js.get_static(&state, "handle")?;
    let task = js.get_static(&state, "task")?;
    promise(js, move |scope| async move {
        let signal = js.get_static(&task, "signal")?;
        let aborted = || js.get_static(&signal, "aborted").map(|v| js.truthy(&v));
        let cancel = bind_shared(
            js,
            "around-cancel-detached",
            &js.record_static(&[("owner", owner.clone()), ("signal", signal.clone())])?,
            |js, [s, _, _]| {
                let [owner, signal] = js.read_slots(&s, ["owner", "signal"])?;
                close(js, [owner, js.get_static(&signal, "reason")?, js.undefined()])
            },
        )?;
        // run-tool-around.ts:98
        js.call_labeled(
            &signal,
            ("addEventListener", "signal.addEventListener"),
            &[
                js.string("abort"),
                cancel.clone(),
                js.record_static(&[("once", js.boolean(true))])?,
            ],
        )?;
        if aborted()? {
            js.invoke(&cancel, &js.undefined(), &[])?;
        }
        let result = drive(js, &scope, [owner, handle.clone(), task, signal.clone()]).await;
        // run-tool-around.ts:113-114
        js.call_labeled(
            &signal,
            ("removeEventListener", "signal.removeEventListener"),
            &[js.string("abort"), cancel],
        )?;
        js.opt_call_labeled(&handle, ("free", "handle.free"), &[])?;
        result
    })
}

async fn drive<J: Js>(
    js: J,
    scope: &crate::js_glue::promise::Scope<J>,
    [owner, handle, task, signal]: [J::Value; 4],
) -> JsResult<J> {
    let mut step = js.get_static(&task, "ticket")?;
    while !js.truthy(&js.get_static(&signal, "aborted")?) {
        wave(js, &owner, &js.get_static(&step, "actions")?)?;
        if js.truthy(&js.get_static(&step, "done")?) {
            close(
                js,
                [
                    owner.clone(),
                    js.new_instance("Error", &[js.string(label("/continuationClosed"))])?,
                    js.undefined(),
                ],
            )?;
            break;
        }
        let take = js.call_static(&js.get_static(&owner, "mailbox")?, "take", &[])?;
        let rows = scope.wait_result(Ok(take)).await?;
        if js.equal(&js.get_static(&rows, "length")?, &js.number(0.)) {
            break;
        }
        let json = live(js, "JSON")?;
        let parse = js.get_static(&json, "parse")?;
        let resume = js.get_static(&handle, "resume")?;
        // run-tool-around.ts:110
        let packet = js.call_labeled(&live(js, "JSON")?, ("stringify", "JSON.stringify"), &[rows])?;
        let reply = js
            .invoke(&resume, &handle, &[packet])
            .or_else(|e| js.member_failure(&resume, "handle.resume", e))?;
        step = js
            .invoke(&parse, &json, &[reply])
            .or_else(|e| js.member_failure(&parse, "JSON.parse", e))?;
    }
    Ok(js.undefined())
}
