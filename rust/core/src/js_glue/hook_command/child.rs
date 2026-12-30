use super::{Js, JsResult, bind_callback, fault, kill_tree};
use crate::js_glue::{
    callback::call_value,
    promise::{Deferred, settle, start},
};
use std::slice::from_ref;

pub(super) fn run<J: Js>(
    js: J,
    config: &J::Value,
    (cwd, payload): (J::Value, J::Value),
    signal: J::Value,
) -> JsResult<J> {
    let hooks = js.get(config, "hooks")?;
    if js.truthy(&js.get(&signal, "aborted")?) {
        return Err(js.throw(fault(
            js,
            &hooks,
            js.string(crate::node::hooks::COMMAND_ABORTED),
            js.get(&signal, "reason")?,
        )?));
    }
    let windows = js.truthy(&js.get(config, "windows")?);
    let child = spawn(js, config, &hooks, (cwd, windows))?;
    let limit = js.get(config, "limit")?;
    let stdout = capture(js, &js.get(&child, "stdout")?, limit.clone())?;
    let stderr = capture(js, &js.get(&child, "stderr")?, limit.clone())?;
    let done = Deferred::new(js)?;
    let data = js.record(&[
        ("hooks", hooks),
        ("child", child.clone()),
        ("signal", signal.clone()),
        ("stdout", stdout),
        ("stderr", stderr),
        ("limit", limit),
        ("windows", js.boolean(windows)),
        ("resolve", done.resolve),
        ("reject", done.reject),
        ("settled", js.boolean(false)),
    ])?;
    install(js, &data, (&child, &signal), js.get(config, "timeout")?)?;
    js.call(&js.get(&child, "stdin")?, "end", &[payload])?;
    Ok(done.promise)
}

fn spawn<J: Js>(js: J, config: &J::Value, hooks: &J::Value, (cwd, windows): (J::Value, bool)) -> JsResult<J> {
    let process_env = js.get(&js.get(hooks, "process")?, "env")?;
    let env = js.object()?;
    js.spread(&env, process_env)?;
    if windows {
        let keys = js.call(&js.global_value("Object")?, "keys", from_ref(&env))?;
        for name in js.elements(&keys)? {
            let upper = js.call(&name, "toUpperCase", &[])?;
            if js.equal(&upper, &js.string("HOOK_PROJECT_DIR")) {
                js.call(&js.global_value("Reflect")?, "deleteProperty", &[env.clone(), name])?;
            }
        }
    }
    js.set(&env, "HOOK_PROJECT_DIR", &cwd)?;
    let invocation = js.get(config, "invocation")?;
    let options = js.record(&[
        ("cwd", cwd),
        ("shell", js.get(&invocation, "shell")?),
        ("stdio", js.string("pipe")),
        ("windowsHide", js.boolean(true)),
        ("detached", js.boolean(!windows)),
        ("env", env),
    ])?;
    js.call(
        hooks,
        "spawn",
        &[js.get(&invocation, "command")?, js.get(&invocation, "args")?, options],
    )
}

fn capture<J: Js>(js: J, stream: &J::Value, limit: J::Value) -> JsResult<J> {
    let data = js.record(&[
        ("chunks", js.array(&[])?),
        ("remaining", limit),
        ("overflow", js.boolean(false)),
    ])?;
    let callback = bind_callback(js, &data, move |[data, chunk, _]| {
        let remaining = js.numeric(&js.get(&data, "remaining")?).unwrap_or_default();
        let length = js.numeric(&js.get(&chunk, "length")?).unwrap_or_default();
        if length > remaining {
            js.set(&data, "overflow", &js.boolean(true))?;
        }
        if remaining != 0.0 {
            let retained = js.call(&chunk, "subarray", &[js.number(0.0), js.number(remaining)])?;
            let retained_length = js.numeric(&js.get(&retained, "length")?).unwrap_or_default();
            js.call(&js.get(&data, "chunks")?, "push", &[retained])?;
            js.set(&data, "remaining", &js.number(remaining - retained_length))?;
        }
        Ok(js.undefined())
    })?;
    js.call(stream, "on", &[js.string("data"), callback])?;
    Ok(data)
}

fn install<J: Js>(
    js: J,
    data: &J::Value,
    (child, signal): (&J::Value, &J::Value),
    timeout: J::Value,
) -> JsResult<J, ()> {
    let abort = bind_callback(js, data, move |[data, _, _]| {
        let reason = js.get(&js.get(&data, "signal")?, "reason")?;
        fail(js, &data, js.string(crate::node::hooks::COMMAND_ABORTED), reason)
    })?;
    let deadline = js.numeric(&timeout).unwrap_or_default();
    let expired = bind_callback(js, data, move |[data, _, _]| {
        fail(
            js,
            &data,
            js.string(&crate::node::hooks::command::timeout_message(deadline)),
            js.undefined(),
        )
    })?;
    let timer = js.timer(deadline, &expired)?;
    js.set(data, "abort", &abort)?;
    js.set(data, "timer", &timer)?;
    js.listen(signal, &abort)?;

    let spawn_error = bind_callback(js, data, move |[data, error, _]| {
        fail(js, &data, js.string("Could not spawn command hook"), error)
    })?;
    let stdin_error = bind_callback(js, data, move |[data, error, _]| {
        let code = js.get(&error, "code")?;
        if matches!(
            js.text(&code).as_deref(),
            Some("EPIPE" | "EOF" | "ECONNRESET" | "ERR_STREAM_DESTROYED")
        ) {
            return Ok(js.undefined());
        }
        fail(js, &data, js.string("Could not write hook input"), error)
    })?;
    let closed = bind_callback(js, data, move |[data, code, signal]| close(js, &data, code, signal))?;
    js.call(child, "on", &[js.string("error"), spawn_error])?;
    js.call(&js.get(child, "stdin")?, "on", &[js.string("error"), stdin_error])?;
    js.call(child, "on", &[js.string("close"), closed])?;
    Ok(())
}

fn cleanup<J: Js>(js: J, data: &J::Value) -> JsResult<J, ()> {
    js.set(data, "settled", &js.boolean(true))?;
    js.clear_timer(js.get(data, "timer")?)?;
    js.unlisten(&js.get(data, "signal")?, &js.get(data, "abort")?)?;
    Ok(())
}

fn fail<J: Js>(js: J, data: &J::Value, message: J::Value, mut cause: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(data, "settled")?) {
        return Ok(js.undefined());
    }
    cleanup(js, data)?;
    let child = js.get(data, "child")?;
    let hooks = js.get(data, "hooks")?;
    let windows = js.truthy(&js.get(data, "windows")?);
    let resolve = js.get(data, "resolve")?;
    let reject = js.get(data, "reject")?;
    start(
        js,
        |scope| async move {
            let killed = call_value(js, &scope, "hooks.command.kill", || {
                kill_tree(js, hooks.clone(), child.clone(), windows)
            })
            .await;
            if let Err(error) = killed {
                let error = js.caught(error)?;
                if js.nullish(&cause) {
                    cause = error;
                }
            }
            for name in ["stdin", "stdout", "stderr"] {
                js.call(&js.get(&child, name)?, "destroy", &[])?;
            }
            Err(js.throw(fault(js, &hooks, message, cause)?))
        },
        move |result| settle(js, &resolve, &reject, result),
    );
    Ok(js.undefined())
}

fn close<J: Js>(js: J, data: &J::Value, code: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(data, "settled")?) {
        return Ok(js.undefined());
    }
    let hooks = js.get(data, "hooks")?;
    let stdout = js.get(data, "stdout")?;
    let stderr = js.get(data, "stderr")?;
    let input = js.record(&[
        ("code", code.clone()),
        ("childSignal", signal),
        ("stdout", js.get(&stdout, "overflow")?),
        ("stderr", js.get(&stderr, "overflow")?),
        ("limit", js.get(data, "limit")?),
    ])?;
    if let Err(error) = js.call(&hooks, "policy", &[js.string("capture"), input]) {
        let error = js.caught(error)?;
        return fail(js, data, js.get(&error, "message")?, js.undefined());
    }
    cleanup(js, data)?;
    let result = (|| {
        js.record(&[
            ("code", code),
            ("stdout", decode(js, &hooks, &stdout)?),
            ("stderr", decode(js, &hooks, &stderr)?),
        ])
    })();
    settle(js, &js.get(data, "resolve")?, &js.get(data, "reject")?, result);
    Ok(js.undefined())
}

fn decode<J: Js>(js: J, hooks: &J::Value, output: &J::Value) -> JsResult<J> {
    let bytes = js.call(&js.get(hooks, "Buffer")?, "concat", &[js.get(output, "chunks")?])?;
    let data = js.copy_bytes(&bytes)?;
    let overflow = js.truthy(&js.get(output, "overflow")?);
    let text = crate::node::hooks::command::decode_capture(&data, overflow);
    Ok(js.string(&text))
}
