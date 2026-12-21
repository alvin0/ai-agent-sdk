//! Capture one provider vector at a time. Retain JS vector identity even
//! when the scheduler interleaves cache hits and reordered fresh vectors.
use super::{Js, JsResult};

pub(super) fn capture<J: Js>(js: J, vectors: &J::Value) -> JsResult<J> {
    let mut indexes = Vec::new();
    let mut values = Vec::new();
    let mut flags = Vec::new();
    crate::js_glue::iterable::for_each(js, vectors, |vector| {
        indexes.push(js.get_static(&vector, "index")?);
        values.push(js.get_static(&vector, "values")?);
        flags.push(js.get_static(&vector, "truncated")?);
        Ok(())
    })?;
    js.record_static(&[
        ("indexes", js.array(&indexes)?),
        ("values", js.array(&values)?),
        ("flags", js.array(&flags)?),
    ])
}

pub(super) fn project<J: Js>(js: J, runs: J::Value, batches: J::Value, cached: J::Value) -> JsResult<J> {
    let mut result = Vec::new();
    let invalid = || js.error("TypeError", "Invalid embedding vector run");
    let index = |v: &J::Value| {
        js.numeric(v)
            .filter(|n| n.is_finite() && n.fract() == 0. && *n >= 0. && *n <= u32::MAX as f64)
            .map(|n| {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "finite integral index checked in the u32 range above"
                )]
                let index = n as u32;
                index
            })
            .ok_or_else(invalid)
    };
    for run in js.elements(&runs)? {
        let row = js.elements(&run)?;
        let (count, source, start) = match row.as_slice() {
            [count, start] => (index(count)?, cached.clone(), index(start)?),
            [count, id, start] => (
                index(count)?,
                js.get_static(&super::batch_at(js, &batches, id.clone())?, "vectors")?,
                index(start)?,
            ),
            _ => return Err(invalid()),
        };
        let end = start.checked_add(count).ok_or_else(invalid)?;
        if end > index(&js.get_static(&source, "length")?)? {
            return Err(invalid());
        }
        for i in start..end {
            result.push(js.indexed(&source, i)?.ok_or_else(invalid)?);
        }
    }
    js.array(&result)
}
