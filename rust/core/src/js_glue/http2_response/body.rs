use super::{Js, JsResult, cancel};
use crate::js_glue::callback::callback_with;

pub(super) fn stream<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    // Bound arguments keep all the state edges visible to the JS collector.
    let start = callback_with(js, state, |js, state, args| {
        let controller = first(js, args);
        js.set(
            &state,
            "controller",
            &js.new_instance("WeakRef", std::slice::from_ref(&controller))?,
        )?;
        js.set(&state, "flowing", &controller)?;
        feed(js, &state)?;
        Ok(js.undefined())
    })?;
    let pull = callback_with(js, state, |js, state, args| {
        let body = js.opt_call(&js.get(&state, "body")?, "deref", &[])?;
        if flag(js, &state, "orphan")? && js.truthy(&js.opt_get(&body, "locked")?) {
            js.set(&state, "orphan", &js.boolean(false))?;
        }
        if !flag(js, &state, "orphan")? && !flag(js, &state, "settled")? {
            js.set(&state, "flowing", &first(js, args))?;
        }
        if flag(js, &state, "paused")? {
            js.set(&state, "paused", &js.boolean(false))?;
            js.opt_call(&js.get(&state, "options")?, "reading", &[])?;
            js.call(&js.get(&state, "source")?, "resume", &[])?;
            arm(js, &state)?;
        }
        Ok(js.undefined())
    })?;
    let stop = callback_with(js, state, |js, state, args| {
        settle(js, &state, first(js, args))?;
        Ok(js.undefined())
    })?;
    let callbacks = js.record(&[("start", start), ("pull", pull), ("cancel", stop)])?;
    let source = js.get(state, "source")?;
    let water_mark = js.record(&[("highWaterMark", js.get(&source, "readableHighWaterMark")?)])?;
    let queue = js.new_instance("ByteLengthQueuingStrategy", &[water_mark])?;
    let body = js.new_instance("ReadableStream", &[callbacks, queue])?;
    js.set(state, "body", &js.new_instance("WeakRef", std::slice::from_ref(&body))?)?;
    Ok(body)
}

pub(super) fn watch_drop<J: Js>(js: J, response: &J::Value, body: J::Value, state: J::Value) -> JsResult<J, ()> {
    let hooks = js.get(&state, "hooks")?;
    let registry = js.get(&hooks, "unreadResponses")?;
    let registry = if js.is_undefined(&registry) {
        registries(js, &hooks)?
    } else {
        registry
    };
    let held = js.record(&[("body", body), ("state", state)])?;
    js.call(&registry, "register", &[response.clone(), held])?;
    Ok(())
}

fn registries<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let drop_body = js.function(move |[state, _, _]| {
        let error = js.new_instance(
            "Error",
            &[js.string("response body was garbage-collected before it was read")],
        )?;
        settle(js, &state, error)?;
        Ok(js.undefined())
    })?;
    let dropped = js.new_instance("FinalizationRegistry", &[drop_body])?;
    let drop_response = callback_with(js, &dropped, |js, dropped, args| {
        let held = first(js, args);
        let body = js.get(&held, "body")?;
        let state = js.get(&held, "state")?;
        if !flag(js, &body, "locked")? && !flag(js, &state, "settled")? {
            js.set(&state, "orphan", &js.boolean(true))?;
            js.set(&state, "flowing", &js.undefined())?;
            js.call(&dropped, "register", &[body, state])?;
        }
        Ok(js.undefined())
    })?;
    let unread = js.new_instance("FinalizationRegistry", &[drop_response])?;
    js.set(hooks, "unreadResponses", &unread)?;
    Ok(unread)
}

fn feed<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let source = js.get(state, "source")?;
    let data = callback_with(js, state, |js, state, args| {
        let controller = controller(js, &state)?;
        if flag(js, &state, "settled")? || js.is_undefined(&controller) {
            return Ok(js.undefined());
        }
        arm(js, &state)?;
        let bytes = js.new_instance("Uint8Array", &[first(js, args)])?;
        js.call(&controller, "enqueue", &[bytes])?;
        let size = js.get(&controller, "desiredSize")?;
        if js.numeric(&size).unwrap_or_default() <= 0.0 && !flag(js, &state, "paused")? {
            js.set(&state, "paused", &js.boolean(true))?;
            js.set(&state, "flowing", &js.undefined())?;
            js.clear_timer(js.get(&state, "timer")?)?;
            js.set(&state, "timer", &js.undefined())?;
            js.call(&js.get(&state, "source")?, "pause", &[])?;
            js.opt_call(&js.get(&state, "options")?, "waiting", &[])?;
        }
        Ok(js.undefined())
    })?;
    js.call(&source, "on", &[js.string("data"), data])?;
    let done = callback_with(js, state, |js, state, args| {
        let controller = controller(js, &state)?;
        if finish(js, &state)? {
            let error = first(js, args);
            if js.truthy(&error) {
                js.opt_call(&controller, "error", &[error])?;
            } else {
                js.opt_call(&controller, "close", &[])?;
            }
        }
        Ok(js.undefined())
    })?;
    let hooks = js.get(state, "hooks")?;
    let options = js.record(&[("writable", js.boolean(false))])?;
    js.call(&hooks, "finished", &[source, options, done])?;
    arm(js, state)
}

fn arm<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let timeout = js.get(&js.get(state, "options")?, "timeoutMs")?;
    if js.is_undefined(&timeout) || flag(js, state, "settled")? {
        return Ok(());
    }
    let timer = js.get(state, "timer")?;
    if !js.is_undefined(&timer) {
        js.call(&timer, "refresh", &[])?;
        return Ok(());
    }
    let fire = callback_with(js, state, |js, state, _| {
        if !flag(js, &state, "paused")? {
            let timeout = js.get(&js.get(&state, "options")?, "timeoutMs")?;
            let timeout = js.global_call("String", &[timeout])?;
            let timeout = js.text(&timeout).unwrap_or_default();
            let message = format!("HTTP/2 response body received no data for {timeout} ms");
            let error = js.new_instance("Error", &[js.string(&message)])?;
            let controller = controller(js, &state)?;
            settle(js, &state, error.clone())?;
            js.opt_call(&controller, "error", &[error])?;
        }
        Ok(js.undefined())
    })?;
    let delay = js.call(&js.global_value("Math")?, "min", &[timeout, js.number(2_147_483_647.0)])?;
    let timer = js.global_call("setTimeout", &[fire, delay])?;
    js.set(state, "timer", &timer)?;
    js.call(&timer, "unref", &[])?;
    Ok(())
}

fn finish<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    if flag(js, state, "settled")? {
        return Ok(false);
    }
    js.set(state, "settled", &js.boolean(true))?;
    js.set(state, "flowing", &js.undefined())?;
    js.clear_timer(js.get(state, "timer")?)?;
    Ok(true)
}

fn settle<J: Js>(js: J, state: &J::Value, reason: J::Value) -> JsResult<J, ()> {
    if finish(js, state)? {
        let stream = js.get(state, "stream")?;
        cancel(js, &stream, reason, &js.get(state, "hooks")?)?;
        let source = js.get(state, "source")?;
        if !js.equal(&source, &stream) {
            js.call(&source, "destroy", &[])?;
        }
    }
    Ok(())
}

fn controller<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let flowing = js.get(state, "flowing")?;
    if js.is_undefined(&flowing) {
        js.opt_call(&js.get(state, "controller")?, "deref", &[])
    } else {
        Ok(flowing)
    }
}

fn flag<J: Js>(js: J, object: &J::Value, key: &str) -> JsResult<J, bool> {
    Ok(js.truthy(&js.get(object, key)?))
}

fn first<J: Js>(js: J, args: &[J::Value]) -> J::Value {
    args.first().cloned().unwrap_or_else(|| js.undefined())
}
