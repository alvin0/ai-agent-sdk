//! Positioned journal appends: a partial write resumes at the committed size; a failed append is
//! truncated back, and a failed rollback invalidates the writer.

use std::cmp::Ordering;

use super::super::{
    Js, JsResult,
    promise::{Scope, promise},
};
use super::hook;

/// `appendJournalLine(segment, line, invalidateWriter)`.
pub(super) fn append_line<J: Js>(js: J, hooks: &J::Value, [segment, line, invalidate]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let buffer = js.call(&js.global_value("Buffer")?, "from", &[line, js.string("utf8")])?;
        let Err(error) = write_all(js, &scope, (&segment, &buffer), &hooks).await else {
            return Ok(js.undefined());
        };
        let write_error = js.caught(error)?;
        if let Err(error) = rollback(js, &scope, &segment).await {
            let cause = js.caught(error)?;
            let message = js.string("journal append rollback failed");
            let failure = hook(js, &hooks, "journalFailure", &[js.string("io"), message, cause])?;
            js.invoke(&invalidate, &js.undefined(), std::slice::from_ref(&failure))?;
            return Err(js.throw(failure));
        }
        Err(js.throw(write_error))
    })
}

async fn write_all<J: Js>(
    js: J,
    scope: &Scope<J>,
    (segment, buffer): (&J::Value, &J::Value),
    hooks: &J::Value,
) -> JsResult<J, ()> {
    let mut offset = 0.0;
    loop {
        let length = js.numeric(&js.get(buffer, "length")?).unwrap_or(f64::NAN);
        if offset.partial_cmp(&length) != Some(Ordering::Less) {
            return Ok(());
        }
        let handle = js.get(segment, "handle")?;
        let write = js.get(&handle, "write")?;
        let at = js.numeric(&js.get(segment, "bytes")?).unwrap_or(f64::NAN) + offset;
        let args = [
            buffer.clone(),
            js.number(offset),
            js.number(length - offset),
            js.number(at),
        ];
        let result = scope.wait_result(js.invoke(&write, &handle, &args)).await?;
        let written = js.get(&result, "bytesWritten")?;
        if js.numeric(&written) == Some(0.0) {
            let message = js.string("journal append made no progress");
            return Err(js.throw(hook(js, hooks, "journalFailure", &[js.string("io"), message])?));
        }
        offset += js.numeric(&written).unwrap_or(f64::NAN);
    }
}

async fn rollback<J: Js>(js: J, scope: &Scope<J>, segment: &J::Value) -> JsResult<J, ()> {
    let handle = js.get(segment, "handle")?;
    let truncate = js.get(&handle, "truncate")?;
    scope
        .wait_result(js.invoke(&truncate, &handle, &[js.get(segment, "bytes")?]))
        .await?;
    scope
        .wait_result(js.call(&js.get(segment, "handle")?, "datasync", &[]))
        .await?;
    Ok(())
}
