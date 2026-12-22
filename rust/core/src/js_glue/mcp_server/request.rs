use super::{Js, JsResult, Scope};
use crate::mcp::{RequestChunk, RequestCopy, read_request_body, request_size_fits};
use std::slice::from_ref;

pub(super) async fn bounded<J: Js>(
    js: J,
    scope: &Scope<J>,
    (request, signal): (&J::Value, &J::Value),
    limit: f64,
) -> JsResult<J, Option<J::Value>> {
    let declared = js.call(&js.get(request, "headers")?, "get", &[js.string("content-length")])?;
    if !js.nullish(&declared) {
        let bytes = js.global_call("Number", &[declared])?;
        if !request_size_fits(js.numeric(&bytes).unwrap_or(f64::NAN), limit) {
            cancel(js, &js.get(request, "body")?)?;
            return Ok(None);
        }
    }
    let init = js.record(&[("signal", signal.clone())])?;
    if !js.nullish(&js.get(request, "body")?) {
        if js.truthy(&js.get(request, "bodyUsed")?) || js.truthy(&js.get(&js.get(request, "body")?, "locked")?) {
            return Ok(None);
        }
        let Some(body) = read(js, scope, (js.get(request, "body")?, signal), limit).await? else {
            return Ok(None);
        };
        js.define(&init, "body", &body)?;
    }
    Ok(Some(js.new_instance("Request", &[request.clone(), init])?))
}

async fn read<J: Js>(
    js: J,
    scope: &Scope<J>,
    (source, signal): (J::Value, &J::Value),
    limit: f64,
) -> JsResult<J, Option<J::Value>> {
    let reader = js.call(&source, "getReader", &[])?;
    let mut buffer = js.new_instance("Uint8Array", &[js.number(0.0)])?;
    let reader_on_abort = reader.clone();
    let abort = js.function(move |_| {
        cancel(js, &reader_on_abort)?;
        Ok(js.undefined())
    })?;
    js.listen(signal, &abort)?;
    let result = read_chunks(js, scope, (&reader, signal), (&mut buffer, limit)).await;
    js.unlisten(signal, &abort)?;
    if !matches!(&result, Ok(Some(_))) {
        cancel(js, &reader)?;
    }
    js.call(&reader, "releaseLock", &[])?;
    match result {
        Ok(Some(bytes)) => Ok(Some(js.call(
            &buffer,
            "subarray",
            &[js.number(0.0), js.number(bytes)],
        )?)),
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    }
}

async fn read_chunks<J: Js>(
    js: J,
    scope: &Scope<J>,
    (reader, signal): (&J::Value, &J::Value),
    (buffer, limit): (&mut J::Value, f64),
) -> JsResult<J, Option<f64>> {
    let read = async {
        js.call(signal, "throwIfAborted", &[])?;
        let tag = byte_tag(js)?;
        read_request_body(
            limit,
            async || {
                let next = scope.wait_result(js.call(reader, "read", &[])).await?;
                js.call(signal, "throwIfAborted", &[])?;
                if js.truthy(&js.get(&next, "done")?) {
                    return Ok(RequestChunk::Done);
                }
                let chunk = js.get(&next, "value")?;
                if !is_byte_chunk(js, &tag, &chunk)? {
                    return Ok(RequestChunk::Invalid);
                }
                let length = js.numeric(&js.get(&chunk, "byteLength")?).unwrap_or_default();
                Ok(RequestChunk::Bytes { length, chunk })
            },
            |chunk, plan| copy(js, buffer, chunk, plan),
        )
        .await
    };
    match read.await {
        Ok(value) => Ok(value),
        Err(_) => {
            js.call(signal, "throwIfAborted", &[])?;
            Ok(None)
        }
    }
}

fn copy<J: Js>(js: J, buffer: &mut J::Value, chunk: J::Value, plan: RequestCopy) -> JsResult<J, ()> {
    if let Some(capacity) = plan.capacity {
        let expanded = js.new_instance("Uint8Array", &[js.number(capacity)])?;
        js.call(&expanded, "set", from_ref(buffer))?;
        *buffer = expanded;
    }
    js.call(buffer, "set", &[chunk, js.number(plan.offset)])?;
    Ok(())
}

fn byte_tag<J: Js>(js: J) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let prototype = js.get(&js.global_value("Uint8Array")?, "prototype")?;
    let parent = js.call(&object, "getPrototypeOf", &[prototype])?;
    let key = js.get(&js.global_value("Symbol")?, "toStringTag")?;
    let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[parent, key])?;
    js.get(&descriptor, "get")
}

fn is_byte_chunk<J: Js>(js: J, tag: &J::Value, chunk: &J::Value) -> JsResult<J, bool> {
    let view = js.call(&js.global_value("ArrayBuffer")?, "isView", from_ref(chunk))?;
    if !js.truthy(&view) {
        return Ok(false);
    }
    let tag = js.invoke(tag, chunk, &[])?;
    Ok(js.text(&tag).as_deref() == Some("Uint8Array"))
}

fn cancel<J: Js>(js: J, source: &J::Value) -> JsResult<J, ()> {
    if !js.nullish(source) {
        let pending = js.call(source, "cancel", &[])?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
    }
    Ok(())
}
