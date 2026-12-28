use super::{Js, JsResult, promise, settle_wait, suppress};
use crate::js_glue::callback::callback_with;
use crate::js_glue::promise::Scope;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone)]
pub(in crate::js_glue) enum Body<V> {
    Host(V),
    Stream(Reader<V>),
}

/// Private reader state stays in Rust. For exported methods, bind the
/// reader and cancellation hook on the JS side so cycles remain collectible.
#[derive(Clone)]
pub(in crate::js_glue) struct Reader<V> {
    pub(in crate::js_glue) reader: V,
    cancelled: V,
    cursor: Rc<Cursor<V>>,
}

struct Cursor<V> {
    closed: Cell<bool>,
    buffered: RefCell<Option<V>>,
}

pub(in crate::js_glue) fn create<J: Js>(js: J, stream: J::Value, cancelled: J::Value) -> JsResult<J, Reader<J::Value>> {
    Ok(Reader {
        reader: js.call(&stream, "getReader", &[])?,
        cancelled,
        cursor: Rc::new(Cursor {
            closed: Cell::new(false),
            buffered: RefCell::new(None),
        }),
    })
}

pub(super) fn wrap<J: Js>(js: J, reader: Reader<J::Value>) -> JsResult<J> {
    let state = js.record_static(&[("reader", reader.reader), ("cancelled", reader.cancelled)])?;
    let body = js.object()?;
    for name in ["read", "readRun", "cancel"] {
        let cursor = reader.cursor.clone();
        let method = callback_with(js, &state, move |js, state, args| {
            let value = args.first().cloned().unwrap_or_else(|| js.undefined());
            dispatch(
                js,
                Reader {
                    reader: js.get_object_static(&state, "reader")?,
                    cancelled: js.get_object_static(&state, "cancelled")?,
                    cursor: cursor.clone(),
                },
                name,
                value,
            )
        })?;
        js.set(&body, name, &method)?;
    }
    Ok(body)
}

fn dispatch<J: Js>(js: J, state: Reader<J::Value>, name: &str, value: J::Value) -> JsResult<J> {
    match name {
        "read" => promise(js, |job| async move { read(js, &job, &state).await }),
        "readRun" => promise(js, |job| async move { read_run(js, &job, &state, value).await }),
        _ => cancel(js, &state, value),
    }
}

pub(in crate::js_glue) async fn read<J: Js>(js: J, job: &Scope<J>, state: &Reader<J::Value>) -> JsResult<J> {
    if state.cursor.closed.get() {
        return Ok(js.null());
    }
    if let Some(buffered) = state.cursor.buffered.take() {
        return Ok(buffered);
    }
    let reader = &state.reader;
    let chunk = settle_wait(job, js.call(reader, "read", &[])).await?;
    if !js.truthy(&js.get(&chunk, "done")?) {
        return js.get(&chunk, "value");
    }
    if !state.cursor.closed.get() {
        release(js, state, reader)?;
    }
    Ok(js.null())
}

pub(in crate::js_glue) async fn read_run<J: Js>(
    js: J,
    job: &Scope<J>,
    state: &Reader<J::Value>,
    max: J::Value,
) -> JsResult<J> {
    let first = read(js, job, state).await?;
    job.checkpoint().await?;
    if js.equal(&first, &js.null()) || has_bytes(js, &first)? {
        return Ok(first);
    }
    let mut count = 1.0;
    while count
        < js.numeric(&js.global_call("Number", std::slice::from_ref(&max))?)
            .unwrap_or(f64::NAN)
    {
        let next = read(js, job, state).await?;
        job.checkpoint().await?;
        if js.equal(&next, &js.null()) {
            break;
        }
        if has_bytes(js, &next)? {
            state.cursor.buffered.replace(Some(next));
            break;
        }
        count += 1.0;
    }
    Ok(js.number(count))
}

fn has_bytes<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.numeric(&js.get(value, "byteLength")?).unwrap_or_default() > 0.0)
}

pub(in crate::js_glue) fn cancel<J: Js>(js: J, state: &Reader<J::Value>, reason: J::Value) -> JsResult<J> {
    if state.cursor.closed.get() {
        return Ok(js.undefined());
    }
    let reader = &state.reader;
    let settlement = suppress(js, &js.call(reader, "cancel", &[reason])?)?;
    let cancelled = &state.cancelled;
    if !js.nullish(cancelled) {
        js.invoke(cancelled, &js.undefined(), &[settlement])?;
    }
    release(js, state, reader)?;
    Ok(js.undefined())
}

fn release<J: Js>(js: J, state: &Reader<J::Value>, reader: &J::Value) -> JsResult<J, ()> {
    state.cursor.closed.set(true);
    js.call(reader, "releaseLock", &[])?;
    Ok(())
}
