//! Journal recovery: bounded segment reads that truncate a torn tail, per-line parsing that keeps
//! each failure for the corruption report, quarantine, and the Rust recovery plan's records.

mod packet;

use super::node_observation::{journal_failure, runtime_policy};
use super::{
    Js, JsResult,
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(inputs, index);
    match action {
        "segmentLines" => {
            let values = [at("0")?, at("1")?];
            let runtime = js.truthy(&at("2")?);
            promise(js, move |scope| async move {
                segment_lines(js, &scope, &hooks, (values, runtime)).await
            })
        }
        "recover" => {
            let input = at("0")?;
            promise(js, move |scope| async move {
                let root = scope.wait_result(hook(js, &hooks, "ensureSafeRoot", &[input])).await?;
                let recovered = recover_with_host(js, &scope, &hooks, (root, false)).await?;
                let result = js.record(&[
                    ("records", js.get(&recovered, "records")?),
                    ("quarantinedSegments", js.get(&recovered, "quarantinedSegments")?),
                    ("truncatedSegments", js.get(&recovered, "truncatedSegments")?),
                ])?;
                hook(js, &hooks, "deepFreeze", &[result])
            })
        }
        "readRuntime" | "recoverRuntime" => {
            let (root, frozen) = (at("0")?, action == "recoverRuntime");
            promise(js, move |scope| async move {
                let result = recover_with_host(js, &scope, &hooks, (root, true)).await?;
                if frozen {
                    hook(js, &hooks, "deepFreeze", &[result])
                } else {
                    Ok(result)
                }
            })
        }
        _ => Err(js.error("TypeError", "Unknown observability-node operation")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn label(runtime: bool) -> &'static str {
    if runtime {
        "runtime journal segment"
    } else {
        "journal segment"
    }
}

fn length<J: Js>(js: J, value: &J::Value) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get(value, "length")?).unwrap_or_default())
}

async fn segment_lines<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    ([root, name], runtime): ([J::Value; 2], bool),
) -> JsResult<J> {
    let path = hook(js, hooks, "join", &[root, name])?;
    let label = label(runtime);
    let info = scope
        .wait_result(hook(js, hooks, "lstat", std::slice::from_ref(&path)))
        .await?;
    let file = js.truthy(&js.call(&info, "isFile", &[])?);
    if !file || js.truthy(&js.call(&info, "isSymbolicLink", &[])?) {
        return Err(js.throw(journal_failure(
            js,
            hooks,
            ("io", js.string(&format!("{label} is not a regular file"))),
            js.undefined(),
        )?));
    }
    let bound = js.get(&js.get(hooks, "JOURNAL_LIMITS")?, "recoverySegmentBytes")?;
    if js.numeric(&js.get(&info, "size")?).unwrap_or_default() > js.numeric(&bound).unwrap_or_default() {
        let message = js.string(&format!("{label} exceeds recovery bound"));
        return Err(js.throw(journal_failure(js, hooks, ("corrupt", message), js.undefined())?));
    }
    scope
        .wait_result(hook(js, hooks, "chmod", &[path.clone(), js.number(f64::from(0o600))]))
        .await?;
    let mut text = scope
        .wait_result(hook(js, hooks, "readFile", &[path.clone(), js.string("utf8")]))
        .await?;
    let newline = js.string("\n");
    let ends = js.truthy(&js.call(&text, "endsWith", std::slice::from_ref(&newline))?);
    let truncated = length(js, &text)? > 0.0 && !ends;
    if truncated {
        let boundary = js
            .numeric(&js.call(&text, "lastIndexOf", std::slice::from_ref(&newline))?)
            .unwrap_or(-1.0)
            + 1.0;
        let kept = js.call(&text, "slice", &[js.number(0.0), js.number(boundary)])?;
        let bytes = js.call(&js.global_value("Buffer")?, "byteLength", std::slice::from_ref(&kept))?;
        scope.wait_result(hook(js, hooks, "truncate", &[path, bytes])).await?;
        text = kept;
    }
    let lines = if length(js, &text)? == 0.0 {
        js.array(&[])?
    } else {
        js.call(
            &js.call(&text, "slice", &[js.number(0.0), js.number(-1.0)])?,
            "split",
            &[newline],
        )?
    };
    js.record(&[("lines", lines), ("truncated", js.boolean(truncated))])
}

async fn recover_with_host<J: Js>(
    js: J,
    scope: &Scope<J>,
    hooks: &J::Value,
    (root, runtime): (J::Value, bool),
) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("root", root.clone()),
        ("runtime", js.boolean(runtime)),
        ("segments", js.new_instance("Map", &[])?),
        ("errors", js.new_instance("Map", &[])?),
    ])?;
    let list = bind_callback(js, &state, move |[state, _, _]| {
        hook(js, &js.get(&state, "hooks")?, "readdir", &[js.get(&state, "root")?])
    })?;
    let read = bind_callback(js, &state, move |[state, name, _]| {
        promise(js, move |scope| read_segment(js, scope, state, name))
    })?;
    let quarantine = bind_callback(js, &state, move |[state, fault, _]| {
        promise(js, move |scope| quarantine(js, scope, state, fault))
    })?;
    let corrupt = bind_callback(js, &state, move |[state, fault, _]| corrupt(js, &state, &fault))?;
    let pairs = [
        ("journal.list", list),
        ("journal.read", read),
        ("journal.quarantine", quarantine),
        ("journal.corrupt", corrupt),
    ];
    let mut entries = Vec::new();
    for (name, callback) in pairs {
        entries.push(js.array(&[js.string(name), callback])?);
    }
    let callbacks = js.new_instance("Map", &[js.array(&entries)?])?;
    let task = js.call(
        &js.call(hooks, "requireRuntime", &[])?,
        "task",
        &[js.string("journal.recover"), js.boolean(runtime), callbacks],
    );
    let plan = scope.wait_result(task).await?;
    let segments = js.get(&state, "segments")?;
    // The portable plan reads segments serially in sorted order. A
    // successful segment contributes every record in order. Quarantine
    // removes the whole segment from this insertion-ordered Map.
    let segments = js.call(&segments, "values", &[])?;
    let groups = js.call(&js.global_value("Array")?, "from", &[segments])?;
    let records = js.call(&groups, "flat", &[])?;
    js.record(&[
        ("records", records),
        ("truncatedSegments", js.get(&plan, "truncatedSegments")?),
        ("quarantinedSegments", js.get(&plan, "quarantinedSegments")?),
    ])
}

async fn read_segment<J: Js>(js: J, scope: Scope<J>, state: J::Value, name: J::Value) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let runtime = js.truthy(&js.get(&state, "runtime")?);
    let values = [js.get(&state, "root")?, name.clone()];
    let segment = segment_lines(js, &scope, &hooks, (values, runtime)).await?;
    let lines = js.get(&segment, "lines")?;
    if !runtime && let Some((records, metadata)) = packet::decode(js, &lines, &name)? {
        js.call(&js.get(&state, "segments")?, "set", &[name, records])?;
        return js.record(&[("lines", metadata), ("truncated", js.get(&segment, "truncated")?)]);
    }
    let (mut records, mut metadata) = (Vec::new(), Vec::new());
    let failures = js.new_instance("Map", &[])?;
    for (index, line) in js.elements(&lines)?.into_iter().enumerate() {
        match parse_line(js, &hooks, runtime, [line, name.clone(), js.number(index as f64 + 1.0)]) {
            Ok((record, key)) => {
                let payload = if runtime {
                    js.stringify(js.get(&record, "payloadJson")?)?
                } else {
                    js.string("")
                };
                metadata.push(js.record(&[("key", js.stringify(key)?), ("payload", payload)])?);
                records.push(record);
            }
            Err(thrown) => {
                js.call(&failures, "set", &[js.number(index as f64), js.caught(thrown)?])?;
                records.push(js.undefined());
                metadata.push(js.null());
            }
        }
    }
    js.call(
        &js.get(&state, "segments")?,
        "set",
        &[name.clone(), js.array(&records)?],
    )?;
    if js.numeric(&js.get(&failures, "size")?).unwrap_or_default() > 0.0 {
        js.call(&js.get(&state, "errors")?, "set", &[name, failures])?;
    }
    js.record(&[
        ("lines", js.array(&metadata)?),
        ("truncated", js.get(&segment, "truncated")?),
    ])
}

/// One recovered line as `(record, key)`.
fn parse_line<J: Js>(
    js: J,
    hooks: &J::Value,
    runtime: bool,
    [line, segment, number]: [J::Value; 3],
) -> JsResult<J, (J::Value, J::Value)> {
    if runtime {
        let record = js.call(hooks, "parseRuntimeJournalLine", &[line, segment, number])?;
        let key = js.get(&record, "key")?;
        return Ok((record, key));
    }
    let envelope = js.call(&js.global_value("JSON")?, "parse", &[line])?;
    let envelope_facts = js.record(&[("envelope", envelope.clone())])?;
    let valid = runtime_policy(js, hooks, ("journal.envelope", envelope_facts), &[])?;
    if !js.truthy(&valid) {
        return Err(js.error("Error", "invalid frame"));
    }
    let (payload, id) = (js.get(&envelope, "payloadJson")?, js.get(&envelope, "eventId")?);
    let event = js.call(&js.global_value("JSON")?, "parse", std::slice::from_ref(&payload))?;
    if !js.truthy(&js.call(hooks, "validObservationEvent", &[event.clone(), id.clone()])?) {
        return Err(js.error("Error", "invalid event"));
    }
    let record = js.record(&[
        ("segment", segment),
        ("line", number),
        ("event", event),
        ("payloadJson", payload),
    ])?;
    Ok((record, id))
}

async fn quarantine<J: Js>(js: J, scope: Scope<J>, state: J::Value, fault: J::Value) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let root = js.get(&state, "root")?;
    let name = js.get(&fault, "name")?;
    let now = js.call(&js.global_value("Date")?, "now", &[])?;
    let target = js.call(&js.string(""), "concat", &[name.clone(), js.string(".corrupt-"), now])?;
    let from = hook(js, &hooks, "join", &[root.clone(), name.clone()])?;
    let to = hook(js, &hooks, "join", &[root, target.clone()])?;
    scope.wait_result(hook(js, &hooks, "rename", &[from, to])).await?;
    js.call(&js.get(&state, "segments")?, "delete", std::slice::from_ref(&name))?;
    js.call(&js.get(&state, "errors")?, "delete", &[name])?;
    Ok(target)
}

fn corrupt<J: Js>(js: J, state: &J::Value, fault: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let runtime = js.truthy(&js.get(state, "runtime")?);
    let name = js.get(fault, "name")?;
    let cause = if js.truthy(&js.get(fault, "duplicate")?) {
        js.new_instance(
            "Error",
            &[js.string(if runtime {
                "conflicting duplicate item"
            } else {
                "invalid event"
            })],
        )?
    } else {
        let failures = js.call(&js.get(state, "errors")?, "get", std::slice::from_ref(&name))?;
        js.opt_call(&failures, "get", &[js.get(fault, "line")?])?
    };
    let text = js
        .text(&js.call(&js.string(""), "concat", &[name])?)
        .unwrap_or_default();
    let message = js.string(&format!("{} {text} has mid-file corruption", label(runtime)));
    Err(js.throw(journal_failure(js, &hooks, ("corrupt", message), cause)?))
}
