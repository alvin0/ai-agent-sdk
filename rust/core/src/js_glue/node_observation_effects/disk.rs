//! Runtime journal disk callbacks: roots, segment listing and reads, the cursor file, the clock and
//! identity, and the one open segment the journal appends to.

use super::super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use super::{arg, hook};

const NAMES: [&str; 16] = [
    "root",
    "directory",
    "list",
    "read",
    "stat",
    "stats",
    "unlink",
    "cursorInfo",
    "cursorJson",
    "persist",
    "clock",
    "identity",
    "open",
    "close",
    "sync",
    "append",
];

/// `runtimeDiskEffects(options, resources)`: `[name, callback]` pairs in registration order.
pub(super) fn effects<J: Js>(js: J, hooks: &J::Value, options: J::Value, resources: J::Value) -> JsResult<J> {
    let mut pairs = Vec::with_capacity(NAMES.len());
    for name in NAMES {
        let state = js.record(&[
            ("hooks", hooks.clone()),
            ("options", options.clone()),
            ("resources", resources.clone()),
            ("name", js.string(name)),
        ])?;
        let callback = callback_with(js, &state, |js, state, args| {
            let name = js.text(&js.get(&state, "name")?).unwrap_or_default();
            effect(js, &state, &name, arg(js, args, 0))
        })?;
        pairs.push(js.array(&[js.string(&format!("runtimeJournal.{name}")), callback])?);
    }
    js.array(&pairs)
}

fn files<J: Js>(js: J, hooks: &J::Value, key: &str) -> JsResult<J> {
    js.get(&js.get(hooks, "JOURNAL_FILES")?, key)
}

/// `join(value.root, value.name)`.
fn path<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    let root = js.get(value, "root")?;
    let name = js.get(value, "name")?;
    hook(js, hooks, "join", &[root, name])
}

fn effect<J: Js>(js: J, state: &J::Value, name: &str, value: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    match name {
        "root" => hook(js, &hooks, "ensureSafeRoot", &[value]),
        "directory" => {
            let directory = hook(js, &hooks, "join", &[value, files(js, &hooks, "runtimeDirectory")?])?;
            hook(js, &hooks, "ensureSafeRoot", &[directory])
        }
        "list" => hook(js, &hooks, "readdir", &[value]),
        "read" | "stat" | "cursorInfo" | "cursorJson" | "open" => asynchronous(js, state, name, value),
        "stats" => stats(js, &hooks, &value),
        "unlink" => hook(js, &hooks, "unlink", &[path(js, &hooks, &value)?]),
        "persist" => {
            let root = js.get(&value, "root")?;
            let cursor = js.call(&js.global_value("JSON")?, "parse", &[js.get(&value, "cursor")?])?;
            hook(
                js,
                &hooks,
                "atomicWriteJson",
                &[root, files(js, &hooks, "runtimeCursor")?, cursor],
            )
        }
        "clock" => clock(js, &js.get(state, "options")?, &value),
        "identity" => {
            let options = js.get(state, "options")?;
            let pid = js.get(&js.global_value("process")?, "pid")?;
            let id = js.call(&options, "segmentId", &[])?;
            let nonce = js.call(
                &hook(js, &hooks, "randomBytes", &[js.number(4.0)])?,
                "toString",
                &[js.string("hex")],
            )?;
            js.record(&[("pid", pid), ("id", id), ("nonce", nonce)])
        }
        "close" => {
            let resources = js.get(state, "resources")?;
            let segment = js.get(&resources, "current")?;
            js.set(&resources, "current", &js.undefined())?;
            if js.nullish(&segment) {
                return Ok(js.undefined());
            }
            js.call(&js.get(&segment, "handle")?, "close", &[])
        }
        "sync" => js.call(
            &js.get(&js.get(&js.get(state, "resources")?, "current")?, "handle")?,
            "datasync",
            &[],
        ),
        _ => {
            let line = js.get(&value, "line")?;
            let offset = js.get(&value, "offset")?;
            let segment = js.object()?;
            js.spread(&segment, js.get(&js.get(state, "resources")?, "current")?)?;
            js.set(&segment, "bytes", &offset)?;
            let keep = js.function(move |[_, _, _]| Ok(js.undefined()))?;
            super::append::append_line(js, &hooks, [segment, line, keep])
        }
    }
}

/// The effects that await a host read before shaping their result.
fn asynchronous<J: Js>(js: J, state: &J::Value, name: &str, value: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let resources = js.get(state, "resources")?;
    let name = name.to_owned();
    promise(js, move |scope| async move {
        match name.as_str() {
            "read" => {
                let journal = scope
                    .wait_result(hook(js, &hooks, "readRuntimeJournal", &[value]))
                    .await?;
                records(js, &journal)
            }
            "stat" => {
                let info = scope
                    .wait_result(hook(js, &hooks, "stat", &[path(js, &hooks, &value)?]))
                    .await?;
                js.record(&[("size", js.get(&info, "size")?), ("mtimeMs", js.get(&info, "mtimeMs")?)])
            }
            "cursorInfo" => {
                let cursor = hook(js, &hooks, "join", &[value, files(js, &hooks, "runtimeCursor")?])?;
                let info = scope.wait_result(hook(js, &hooks, "lstat", &[cursor])).await?;
                js.record(&[
                    ("file", js.call(&info, "isFile", &[])?),
                    ("symlink", js.call(&info, "isSymbolicLink", &[])?),
                    ("size", js.get(&info, "size")?),
                ])
            }
            "cursorJson" => {
                let cursor = hook(js, &hooks, "join", &[value, files(js, &hooks, "runtimeCursor")?])?;
                let text = scope
                    .wait_result(hook(js, &hooks, "readFile", &[cursor, js.string("utf8")]))
                    .await?;
                js.call(&js.global_value("JSON")?, "parse", &[text])
            }
            _ => {
                let (root, name, day) = (js.get(&value, "root")?, js.get(&value, "name")?, js.get(&value, "day")?);
                let opening = hook(
                    js,
                    &hooks,
                    "openExclusiveFile",
                    &[root.clone(), name.clone(), js.string("positioned")],
                );
                let handle = scope.wait_result(opening).await?;
                let current = js.record(&[
                    ("root", root.clone()),
                    ("name", name.clone()),
                    ("day", day),
                    ("handle", handle),
                ])?;
                js.set(&resources, "current", &current)?;
                hook(js, &hooks, "join", &[root, name])
            }
        }
    })
}

/// Sizes of the named files; a missing file reads as `null`.
fn stats<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    let root = js.get(value, "root")?;
    let size = js.function(move |[info, _, _]| js.record(&[("size", js.get(&info, "size")?)]))?;
    let missing = js.function(move |[_, _, _]| Ok(js.null()))?;
    let mut pending = Vec::new();
    for name in js.elements(&js.get(value, "names")?)? {
        let read = hook(js, hooks, "stat", &[hook(js, hooks, "join", &[root.clone(), name])?])?;
        pending.push(js.call(&read, "then", &[size.clone(), missing.clone()])?);
    }
    js.call(&js.global_value("Promise")?, "all", &[js.array(&pending)?])
}

/// The journal clock: a valid `Date`, read as a UTC day or epoch milliseconds.
fn clock<J: Js>(js: J, options: &J::Value, value: &J::Value) -> JsResult<J> {
    let now = js.call(options, "now", &[])?;
    let valid = js.is_instance(&now, &js.global_value("Date")?)?
        && !js.numeric(&js.call(&now, "getTime", &[])?).is_none_or(f64::is_nan);
    if !valid {
        return Err(js.error("TypeError", "journal now must return a valid Date"));
    }
    if js.equal(value, &js.string("day")) {
        js.call(
            &js.call(&now, "toISOString", &[])?,
            "slice",
            &[js.number(0.0), js.number(10.0)],
        )
    } else {
        js.call(&now, "getTime", &[])
    }
}

/// `runtimeJournalFault(raw, resolve, failure)`: Rust faults become journal failures.
pub(super) fn fault<J: Js>(js: J, hooks: &J::Value, [raw, resolve, failure]: [J::Value; 3]) -> JsResult<J> {
    let kind = |name: &str| -> JsResult<J, bool> { Ok(js.equal(&js.get(&raw, "nodeFault")?, &js.string(name))) };
    if kind("type")? {
        return js.construct(&js.global_value("TypeError")?, &[js.get(&raw, "message")?]);
    }
    let mut cause = js.invoke(&resolve, &js.undefined(), &[js.get(&raw, "cause")?])?;
    if js.equal(&cause, &js.get(&raw, "cause")?) && js.type_of(&cause) == Type::Object && js.has(&cause, "message")? {
        let message = js.global_call("String", &[js.get(&cause, "message")?])?;
        cause = js.construct(&js.global_value("Error")?, &[message])?;
    }
    if kind("failed")? {
        cause = failure;
    }
    let code = js.string(if kind("corrupt")? { "corrupt" } else { "io" });
    hook(js, hooks, "journalFailure", &[code, js.get(&raw, "message")?, cause])
}

/// The recovered records, narrowed to the fields the journal reads back.
fn records<J: Js>(js: J, journal: &J::Value) -> JsResult<J> {
    let mut records = Vec::new();
    for record in js.elements(&js.get(journal, "records")?)? {
        records.push(js.record(&[
            ("key", js.get(&record, "key")?),
            ("payloadJson", js.get(&record, "payloadJson")?),
            ("segment", js.get(&record, "segment")?),
        ])?);
    }
    js.array(&records)
}
