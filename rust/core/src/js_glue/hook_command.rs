use super::{
    Js, JsResult,
    callback::{bind_callback, call_value},
    promise::promise,
};
use std::slice::from_ref;

mod child;

pub(super) fn create<J: Js>(js: J, options: J::Value, hooks: J::Value) -> JsResult<J> {
    let timeout = js.call(&hooks, "timeoutMs", &[js.get(&options, "timeoutMs")?])?;
    let limit = js.call(&hooks, "maxOutputBytes", &[js.get(&options, "maxOutputBytes")?])?;
    let process = js.get(&hooks, "process")?;
    let windows = js.equal(&js.get(&process, "platform")?, &js.string("win32"));
    let input = js.object()?;
    js.spread(&input, options.clone())?;
    js.set(&input, "windows", &js.boolean(windows))?;
    let invocation = js.call(&hooks, "policy", &[js.string("invocation"), input])?;
    let data = js.record(&[
        ("options", options),
        ("hooks", hooks),
        ("timeout", timeout),
        ("limit", limit),
        ("windows", js.boolean(windows)),
        ("invocation", invocation),
    ])?;
    bind_callback(js, &data, move |[data, input, _]| {
        promise(js, |scope| async move {
            let hooks = js.get(&data, "hooks")?;
            match run(js, &scope, (&data, &hooks), input).await {
                Ok(value) => Ok(value),
                Err(error) => rethrow(js, &hooks, error),
            }
        })
    })
}

fn rethrow<J: Js>(js: J, hooks: &J::Value, error: J::Error) -> JsResult<J> {
    let error = js.caught(error)?;
    if js.is_instance(&error, &js.get(hooks, "HookHandlerError")?)? {
        Err(js.throw(error))
    } else {
        Err(js.throw(fault(js, hooks, js.string(crate::node::hooks::COMMAND_FAILED), error)?))
    }
}

async fn run<J: Js>(
    js: J,
    scope: &super::promise::Scope<J>,
    (data, hooks): (&J::Value, &J::Value),
    input: J::Value,
) -> JsResult<J> {
    let options = js.get(data, "options")?;
    let process = js.get(hooks, "process")?;
    let project_dir = js.get(&options, "projectDir")?;
    let base = if js.nullish(&project_dir) {
        js.call(&process, "cwd", &[])?
    } else {
        project_dir
    };
    let cwd = js.call(hooks, "resolve", &[base])?;
    let payload = js.call(hooks, "wireJson", &[input.clone(), cwd.clone()])?;
    let signal = js.get(&input, "signal")?;
    let output = call_value(js, scope, "hooks.command", || {
        child::run(js, data, (cwd, payload), signal)
    })
    .await?;
    let event = js.get(&input, "hookEventName")?;
    js.set(&output, "event", &event)?;
    let result = js.call(hooks, "policy", &[js.string("commandOutput"), output])?;
    let mapped = js.get(&result, "output")?;
    if js.is_undefined(&mapped) {
        let value = js.get(&result, "value")?;
        return Ok(if js.nullish(&value) { js.undefined() } else { value });
    }
    js.call(
        hooks,
        "mapOutput",
        &[
            js.get(&input, "hookEventName")?,
            mapped,
            js.get(&options, "onDiagnostic")?,
        ],
    )
}

fn fault<J: Js>(js: J, hooks: &J::Value, message: J::Value, cause: J::Value) -> JsResult<J> {
    let options = js.record(&[("cause", cause)])?;
    js.construct(&js.get(hooks, "HookHandlerError")?, &[message, options])
}

fn kill_tree<J: Js>(js: J, hooks: J::Value, child: J::Value, windows: bool) -> JsResult<J> {
    let pid = js.get(&child, "pid")?;
    if !js.truthy(&pid) {
        return Ok(js.undefined());
    }
    let process = js.get(&hooks, "process")?;
    if !windows {
        let pid = js.number(-js.numeric(&pid).unwrap_or(f64::NAN));
        if let Err(error) = js.call(&process, "kill", &[pid, js.string("SIGKILL")]) {
            js.caught(error)?;
            js.call(&child, "kill", &[])?;
        }
        return Ok(js.undefined());
    }
    let root = js.get(&js.get(&process, "env")?, "SystemRoot")?;
    let program = if js.truthy(&root) {
        js.call(
            &hooks,
            "join",
            &[root, js.string("System32"), js.string("taskkill.exe")],
        )?
    } else {
        js.string("taskkill.exe")
    };
    let args = js.array(&[
        js.string("/PID"),
        js.global_call("String", from_ref(&pid))?,
        js.string("/T"),
        js.string("/F"),
    ])?;
    let options = js.record(&[("windowsHide", js.boolean(true)), ("timeout", js.number(5000.0))])?;
    let done = super::promise::Deferred::new(js)?;
    let data = js.record(&[("child", child), ("resolve", done.resolve), ("reject", done.reject)])?;
    let callback = bind_callback(js, &data, move |[data, error, _]| {
        let result = if js.truthy(&error) {
            js.call(&js.get(&data, "child")?, "kill", &[])
        } else {
            Ok(js.undefined())
        };
        super::promise::settle(js, &js.get(&data, "resolve")?, &js.get(&data, "reject")?, result);
        Ok(js.undefined())
    })?;
    js.call(&hooks, "execFile", &[program, args, options, callback])?;
    Ok(done.promise)
}
