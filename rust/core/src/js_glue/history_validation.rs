pub(super) mod batch;
pub(super) mod candidate;
mod content;
mod event;
mod index;
mod text;
mod window;

use super::{Js, JsResult, Type, callback::CallbackScope, sync_policy};
use crate::history::{HistoryIndex, storage::check_bytes};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.get_static(args, "0")?;
    let first = js.get_static(args, "1")?;
    let second = js.get_static(args, "2")?;
    let third = js.get_static(args, "3")?;
    let fourth = || js.get_static(args, "4");
    match js.text(&method).as_deref() {
        Some("index") => index::create(js, HistoryIndex::default()),
        Some("empty") => state(js, &js.undefined()),
        Some("clone") => state(js, &first),
        Some("snapshot") => snapshot(js, &first, &second),
        Some("limits") => bytes(js, &first, &second, &third),
        Some("candidate") => {
            let capture = candidate::Candidate::new(js, &fourth()?, &js.get_static(args, "5")?)?;
            let (entry, bytes) = capture.make([first, second, third])?;
            js.record(&[("entry", entry), ("bytes", bytes)])
        }
        Some("entries") => entries(js, &first, (js.truthy(&second), third)),
        Some("admit") => admit(js, &first, &second, (None, js.truthy(&third))),
        Some("visible") => update_visible(js, &first, &second),
        Some("surface") => surface(js, &first, &second, (&third, js.truthy(&fourth()?))),
        Some("hasMessage") => Ok(js.boolean(has_message(js, &first)?)),
        Some("event") => {
            event::validate(js, first, second, (&third, js.truthy(&fourth()?)))?;
            Ok(js.undefined())
        }
        Some("message") => {
            event::validate_message(js, first, &second, (&third, js.truthy(&fourth()?)))?;
            Ok(js.undefined())
        }
        Some("result" | "content") => {
            content::validate(
                js,
                js.text(&method).as_deref().unwrap_or_default(),
                first,
                (&second, &third),
            )?;
            Ok(js.undefined())
        }
        Some("simple") => match content::simple(js, &first, false)? {
            Some(fields) => js.array(&fields),
            None => Ok(js.undefined()),
        },
        _ => Err(js.error("TypeError", "Unknown history validation operation")),
    }
}

pub(super) fn initial_state<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    state_with_index(js, &js.undefined(), || index::fresh(js, hooks))
}

fn state<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    state_with_index(js, source, || index::create(js, HistoryIndex::default()))
}

fn state_with_index<J: Js>(js: J, source: &J::Value, new: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let result = js.object()?;
    for key in ["messageIds", "toolCallIds", "nativeToolIds", "toolCallEventIds"] {
        let set = js.new_instance("Set", &[js.opt_get_static(source, key)?])?;
        js.set(&result, key, &set)?;
    }
    let index = if js.is_undefined(source) {
        new()?
    } else {
        js.call_static(&js.get_static(source, "index")?, "fork", &[])?
    };
    js.set(&result, "index", &index)?;
    Ok(result)
}

fn snapshot<J: Js>(js: J, value: &J::Value, limit: &J::Value) -> JsResult<J> {
    let context = json!({
        "object": js.type_of(value) == Type::Object,
        "maxEntries": sync_policy::encode(js, limit.clone())?,
    });
    let mut entries = js.undefined();
    sync_policy::agent(js, "historyRestore", &context, |kind, _| {
        if kind == "version" {
            let version = js.get_static(value, "version")?;
            return Ok(if js.equal(&version, &js.number(1.0)) {
                json!(1)
            } else {
                Value::Null
            });
        }
        if !js.is_array(&js.get_static(value, "entries")?)? {
            return Ok(Value::Null);
        }
        entries = js.get_static(value, "entries")?;
        sync_policy::encode(js, js.get_static(&entries, "length")?)
    })?;
    Ok(entries)
}

fn bytes<J: Js>(js: J, entries: &J::Value, limits: &J::Value, measure: &J::Value) -> JsResult<J> {
    use std::{cell::Cell, rc::Rc};

    let total = Rc::new(Cell::new(0.0));
    let running = Rc::clone(&total);
    let limits = limits.clone();
    let mut callbacks = CallbackScope::new(js);
    let check = callbacks.function(move |[sizes, _, _]| {
        let sizes: Vec<_> = js
            .copy_bytes(&sizes)?
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .map(f64::from_ne_bytes)
            .collect();
        let entry = js.get_static(&limits, "maxEntryBytes")?;
        let all = js.get_static(&limits, "maxBytes")?;
        let [status, next] = check_bytes(&sizes, running.get(), number(js, &entry), number(js, &all));
        let (prefix, limit) = match status {
            1.0 => ("history snapshot entry exceeds the ", entry),
            2.0 => ("history snapshot exceeds the ", all),
            _ => {
                running.set(next);
                return Ok(js.undefined());
            }
        };
        let message = js.call_static(&js.string(prefix), "concat", &[limit, js.string("-byte limit")])?;
        Err(js.throw(js.new_instance("RangeError", &[message])?))
    })?;
    js.invoke(measure, &js.undefined(), &[entries.clone(), js.number(512.0), check])?;
    Ok(js.number(total.get()))
}

fn entries<J: Js>(js: J, entries: &J::Value, (native, capture): (bool, J::Value)) -> JsResult<J> {
    let state = state(js, &js.undefined())?;
    let mut batch = batch::Batch::new(
        js,
        &state,
        (
            native && number(js, &js.get_static(entries, "length")?) >= 512.0,
            capture,
        ),
    )?;
    let mut index = 0_u32;
    let result = (|| {
        while f64::from(index) < number(js, &js.get_static(entries, "length")?) {
            if let Some(batch) = &mut batch
                && batch.capture_prefix(entries, &mut index)?
            {
                continue;
            }
            let entry = js.get(entries, &index.to_string())?;
            if let Some(batch) = &mut batch
                && batch.enqueue_snapshot(&entry, index)?
            {
                index += 1;
                continue;
            }
            snapshot_entry(js, &entry, index, native)?;
            admit(js, &entry, &state, (batch.as_mut(), native))?;
            index += 1;
        }
        batch.as_mut().map_or(Ok(()), batch::Batch::flush)
    })();
    if let Err(error) = result {
        let flushed = batch.as_mut().map_or(Ok(()), batch::Batch::flush);
        js.call_static(&js.get_static(&state, "index")?, "free", &[])?;
        flushed?;
        return Err(error);
    }
    Ok(state)
}

fn snapshot_entry<J: Js>(js: J, entry: &J::Value, index: u32, native: bool) -> JsResult<J, ()> {
    let invalid = || js.error("TypeError", &format!("invalid history entry at index {index}"));
    if native && js.is_undefined(entry) {
        return Err(invalid());
    }
    if native && js.equal(&js.get_static(entry, "seq")?, &js.number(f64::from(index) + 1.0)) {
        let event = js.get_static(entry, "event")?;
        if js.type_of(&event) == Type::Object && js.has(&event, "kind")? {
            let kind = js.get_static(&event, "kind")?;
            if js.equal(&kind, &js.string("user")) {
                return Ok(());
            }
        }
    }
    if js.is_undefined(entry)
        || !js.equal(&js.get_static(entry, "seq")?, &js.number(f64::from(index) + 1.0))
        || js.type_of(&js.get_static(entry, "event")?) != Type::Object
        || !js.has(&js.get_static(entry, "event")?, "kind")?
    {
        return Err(js.error("TypeError", &format!("invalid history entry at index {index}")));
    }
    let kind = js.get_static(&js.get_static(entry, "event")?, "kind")?;
    let label = js.global_call("String", &[kind])?;
    if !js
        .text(&label)
        .is_some_and(|kind| event::EVENT_KINDS.contains(&kind.as_str()))
    {
        return Err(js.error("TypeError", &format!("unknown history event kind at index {index}")));
    }
    Ok(())
}

pub(super) fn admit<J: Js>(
    js: J,
    entry: &J::Value,
    state: &J::Value,
    (batch, native): (Option<&mut batch::Batch<J>>, bool),
) -> JsResult<J> {
    if let Some(batch) = batch {
        if batch.enqueue(entry)? {
            return Ok(js.undefined());
        }
        batch.flush()?;
    }
    event::validate(
        js,
        js.get_static(entry, "event")?,
        js.get_static(entry, "seq")?,
        (state, native),
    )?;
    let op = js.get_static(entry, "surfaceOp")?;
    let seq = js.get_static(entry, "seq")?;
    let index = js.get_static(state, "index")?;
    let carries_message = has_message(js, &js.get_static(entry, "event")?)?;
    surface(js, &op, &seq, (&index, carries_message))?;
    update_visible(js, entry, &index)
}

fn has_message<J: Js>(js: J, event: &J::Value) -> JsResult<J, bool> {
    for kind in crate::history::selectors::MESSAGE_KINDS {
        if js.equal(&js.get_static(event, "kind")?, &js.string(kind)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn update_visible<J: Js>(js: J, entry: &J::Value, index: &J::Value) -> JsResult<J> {
    if !js.equal(&js.get_static(entry, "surfaceOp")?, &js.string("append")) {
        let op = js.get_static(entry, "surfaceOp")?;
        let targets = js.get_static(&op, "targets")?;
        if js.is_undefined(&targets) {
            js.call_static(
                index,
                "removeRange",
                &[js.get_static(&op, "from")?, js.get_static(&op, "to")?],
            )?;
        } else {
            js.call_static(index, "removeTargets", &[js.get_static(&op, "targets")?])?;
        }
    }
    if has_message(js, &js.get_static(entry, "event")?)? {
        js.call_static(index, "recordMessage", &[js.get_static(entry, "seq")?])?;
    }
    Ok(js.undefined())
}

fn surface<J: Js>(js: J, op: &J::Value, seq: &J::Value, (index, replacement): (&J::Value, bool)) -> JsResult<J> {
    if js.equal(op, &js.string("append")) {
        return Ok(js.undefined());
    }
    let next = number(js, seq);
    if js.type_of(op) != Type::Object
        || !js.equal(&js.get_static(op, "op")?, &js.string("replace"))
        || !integer(js, &js.get_static(op, "from")?)
        || !integer(js, &js.get_static(op, "to")?)
        || number(js, &js.get_static(op, "from")?) < 1.0
        || number(js, &js.get_static(op, "to")?) < number(js, &js.get_static(op, "from")?)
        || number(js, &js.get_static(op, "to")?) >= next
    {
        return Err(js.error(
            "TypeError",
            "history replace span must reference an earlier inclusive sequence range",
        ));
    }
    if !js.is_undefined(&js.get_static(op, "targets")?) {
        if !validate_targets(js, &js.get_static(op, "targets")?, next)? {
            return Err(js.error(
                "TypeError",
                "history replace targets must be unique earlier sequence numbers",
            ));
        }
        let mut scope = super::callback::CallbackScope::new(js);
        let span = op.clone();
        let outside = scope.function(move |[target, _, _]| {
            let target = number(js, &target);
            Ok(js.boolean(
                target < number(js, &js.get_static(&span, "from")?)
                    || target > number(js, &js.get_static(&span, "to")?),
            ))
        })?;
        if js.truthy(&js.call_static(&js.get_static(op, "targets")?, "some", &[outside])?) {
            return Err(js.error(
                "TypeError",
                "history replace targets must stay within its inclusive sequence range",
            ));
        }
    }
    ensure_visible(js, op, index, replacement)?;
    Ok(js.undefined())
}

fn ensure_visible<J: Js>(js: J, op: &J::Value, index: &J::Value, replacement: bool) -> JsResult<J, ()> {
    if !js.is_undefined(index) {
        if !replacement {
            return Err(js.error("TypeError", "history replacement entry must carry a message"));
        }
        let visible = if js.is_undefined(&js.get_static(op, "targets")?) {
            js.truthy(&js.call_static(
                index,
                "hasVisibleInRange",
                &[js.get_static(op, "from")?, js.get_static(op, "to")?],
            )?)
        } else {
            js.equal(
                &js.call_static(
                    index,
                    "firstInvisible",
                    &[js.get_static(op, "targets")?, js.boolean(true)],
                )?,
                &js.number(-1.0),
            )
        };
        if !visible {
            return Err(js.error(
                "TypeError",
                "history replace targets must reference current visible messages",
            ));
        }
    }
    Ok(())
}

fn validate_targets<J: Js>(js: J, targets: &J::Value, next: f64) -> JsResult<J, bool> {
    let size = js.get_static(targets, "length")?;
    if js.equal(&size, &js.number(0.0)) {
        return Ok(false);
    }
    let set = js.new_instance("Set", std::slice::from_ref(targets))?;
    if !js.equal(&js.get_static(&set, "size")?, &js.get_static(targets, "length")?) {
        return Ok(false);
    }
    let mut scope = super::callback::CallbackScope::new(js);
    let invalid = scope.function(move |[target, _, _]| {
        let value = number(js, &target);
        Ok(js.boolean(!integer(js, &target) || value < 1.0 || value >= next))
    })?;
    Ok(!js.truthy(&js.call_static(targets, "some", &[invalid])?))
}

fn integer<J: Js>(js: J, value: &J::Value) -> bool {
    number(js, value).fract() == 0.0
}
fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}

fn reject<J: Js, T>(js: J, message: J::Value) -> JsResult<J, T> {
    Err(js.throw(js.new_instance("TypeError", &[message])?))
}
