//! Filesystem tasks: Rust drives safe-root and atomic-write protocols through these Node callbacks;
//! an exclusively opened handle is returned to the caller with the task result.

use super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use super::{arg, hook};

const CALLBACKS: [&str; 17] = [
    "resolve",
    "join",
    "basename",
    "dirname",
    "mkdir",
    "realpath",
    "lstat",
    "fstat",
    "chmod",
    "uuid",
    "openExclusive",
    "close",
    "unlink",
    "writeJson",
    "sync",
    "rename",
    "syncDirectory",
];

/// `filesystemTask(operation, input, value)`: `{ result, handle }`.
pub(super) fn task<J: Js>(js: J, hooks: &J::Value, [operation, input, value]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let files = js.object()?;
        let runtime = hook(js, &hooks, "requireRuntime", &[])?;
        let run = js.get(&runtime, "task")?;
        let callbacks = callbacks(js, &hooks, &files, value)?;
        let rehydrate = callback_with(js, &hooks, |js, hooks, args| {
            rehydrate(js, &hooks, arg(js, args, 0), arg(js, args, 1))
        })?;
        let args = [operation, input, callbacks, js.undefined(), rehydrate];
        let result = scope.wait_result(js.invoke(&run, &runtime, &args)).await?;
        js.record(&[("result", result), ("handle", js.get(&files, "handle")?)])
    })
}

fn callbacks<J: Js>(js: J, hooks: &J::Value, files: &J::Value, value: J::Value) -> JsResult<J> {
    let mut entries = Vec::with_capacity(CALLBACKS.len());
    for name in CALLBACKS {
        let state = js.record(&[
            ("hooks", hooks.clone()),
            ("files", files.clone()),
            ("value", value.clone()),
            ("name", js.string(name)),
        ])?;
        let callback = callback_with(js, &state, |js, state, args| {
            let name = js.text(&js.get(&state, "name")?).unwrap_or_default();
            callback(js, &state, &name, arg(js, args, 0))
        })?;
        entries.push(js.array(&[js.string(&format!("journal.fs.{name}")), callback])?);
    }
    js.new_instance("Map", &[js.array(&entries)?])
}

fn handle<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.get(&js.get(state, "files")?, "handle")
}

fn spread_hook<J: Js>(js: J, hooks: &J::Value, name: &str, value: &J::Value) -> JsResult<J> {
    hook(js, hooks, name, &js.elements(value)?)
}

fn callback<J: Js>(js: J, state: &J::Value, name: &str, value: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    match name {
        "resolve" | "basename" | "dirname" | "realpath" | "unlink" => hook(js, &hooks, name, &[value]),
        "join" | "chmod" | "rename" => spread_hook(js, &hooks, name, &value),
        "mkdir" => {
            let options = js.record(&[("recursive", js.boolean(true)), ("mode", js.number(f64::from(0o700)))])?;
            hook(js, &hooks, "mkdir", &[value, options])
        }
        "uuid" => hook(js, &hooks, "randomUUID", &[]),
        "close" | "sync" => js.call(&handle(js, state)?, name, &[]),
        "writeJson" => {
            let handle = handle(js, state)?;
            let write = js.get(&handle, "writeFile")?;
            let text = js.call(&js.global_value("JSON")?, "stringify", &[js.get(state, "value")?])?;
            js.invoke(&write, &handle, &[text, js.string("utf8")])
        }
        _ => {
            let state = state.clone();
            let name = name.to_owned();
            promise(js, move |scope| async move {
                awaited(js, &scope, (&state, &name), value).await
            })
        }
    }
}

async fn awaited<J: Js>(js: J, scope: &Scope<J>, (state, name): (&J::Value, &str), value: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    match name {
        "lstat" => metadata(js, &scope.wait_result(hook(js, &hooks, "lstat", &[value])).await?),
        "fstat" => metadata(js, &scope.wait_result(js.call(&handle(js, state)?, "stat", &[])).await?),
        "openExclusive" => {
            let (path, positioned) = (js.get(&value, "0")?, js.get(&value, "1")?);
            let flags = open_flags(js, &hooks, js.truthy(&positioned))?;
            let opening = hook(
                js,
                &hooks,
                "open",
                &[path, js.number(flags), js.number(f64::from(0o600))],
            );
            let opened = scope.wait_result(opening).await?;
            js.set(&js.get(state, "files")?, "handle", &opened)?;
            Ok(js.undefined())
        }
        _ => {
            let read_only = js.get(&js.get(&hooks, "constants")?, "O_RDONLY")?;
            let directory = scope.wait_result(hook(js, &hooks, "open", &[value, read_only])).await?;
            let synced = scope.wait_result(js.call(&directory, "sync", &[])).await;
            let ignore = js.function(move |[_, _, _]| Ok(js.undefined()))?;
            let closing = js.call(&js.call(&directory, "close", &[])?, "catch", &[ignore]);
            scope.wait_result(closing).await?;
            synced.map(|_| js.undefined())
        }
    }
}

/// `O_WRONLY | O_CREAT | O_EXCL | (positioned ? 0 : O_APPEND) | O_NOFOLLOW` where available.
fn open_flags<J: Js>(js: J, hooks: &J::Value, positioned: bool) -> JsResult<J, f64> {
    let constants = js.get(hooks, "constants")?;
    let flag = |name: &str| -> JsResult<J, f64> { Ok(js.numeric(&js.get(&constants, name)?).unwrap_or(0.0)) };
    let no_follow = if js.has(&constants, "O_NOFOLLOW")? {
        flag("O_NOFOLLOW")?
    } else {
        0.0
    };
    let append = if positioned { 0.0 } else { flag("O_APPEND")? };
    Ok(bitwise_or(&[
        flag("O_WRONLY")?,
        flag("O_CREAT")?,
        flag("O_EXCL")?,
        append,
        no_follow,
    ]))
}

/// `a | b | ...` over non-negative 31-bit flag values.
fn bitwise_or(values: &[f64]) -> f64 {
    (0..31)
        .map(|bit| 2f64.powi(bit))
        .filter(|weight| {
            values
                .iter()
                .any(|value| (value / weight).floor().rem_euclid(2.0) >= 1.0)
        })
        .sum()
}

fn metadata<J: Js>(js: J, info: &J::Value) -> JsResult<J> {
    js.record(&[
        ("directory", js.call(info, "isDirectory", &[])?),
        ("file", js.call(info, "isFile", &[])?),
        ("symlink", js.call(info, "isSymbolicLink", &[])?),
        ("device", js.get(info, "dev")?),
        ("inode", js.get(info, "ino")?),
    ])
}

/// Task faults: type faults stay `TypeError`; the rest are I/O failures with a resolved cause.
fn rehydrate<J: Js>(js: J, hooks: &J::Value, raw: J::Value, resolve: J::Value) -> JsResult<J> {
    if js.equal(&js.get(&raw, "nodeFault")?, &js.string("type")) {
        return js.construct(&js.global_value("TypeError")?, &[js.get(&raw, "message")?]);
    }
    let code = js.get(&js.get(hooks, "NODE_OBSERVATION_ERROR_CODES")?, "io")?;
    let message = js.get(&raw, "message")?;
    let options = if js.is_undefined(&js.get(&raw, "cause")?) {
        js.undefined()
    } else {
        js.record(&[(
            "cause",
            js.invoke(&resolve, &js.undefined(), &[js.get(&raw, "cause")?])?,
        )])?
    };
    js.construct(&js.get(hooks, "NodeObservationError")?, &[code, message, options])
}
