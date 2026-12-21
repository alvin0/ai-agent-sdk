// The journal window owns IDs and byte accounting. Host references remain
// outside the metadata packet, including a detached non-text stopping row.
use super::{Js, JsResult, Type, batch::Batch, sync_policy};
use serde_json::Value;

impl<J: Js> Batch<J> {
    pub(super) fn capture_prefix(&mut self, entries: &J::Value, index: &mut u32) -> JsResult<J, bool> {
        let js = self.js;
        let start = f64::from(*index);
        let end = (start + 512.).min(super::number(js, &js.get_static(entries, "length")?));
        let mut sizes = Vec::new();
        let Some(reply) = self.window((start, end), (entries.clone(), js.undefined()), &mut sizes)? else {
            return Ok(false);
        };
        if js.has(&reply, "failure")? {
            return Err(js.throw(js.get_static(&reply, "failure")?));
        }
        *index += u32::try_from(sizes.len()).map_err(|_| js.error("RangeError", "Invalid history window"))?;
        Ok(f64::from(*index) == end)
    }

    pub(in crate::js_glue) fn window(
        &mut self,
        (start, end): (f64, f64),
        (source, append): (J::Value, J::Value),
        sizes: &mut Vec<f64>,
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.is_undefined(&self.capture) || !self.rows.is_empty() {
            return Ok(None);
        }
        let read = js.get_static(&self.capture, "window")?;
        if js.type_of(&read) != Type::Function {
            return Ok(None);
        }
        let base = if js.is_undefined(&append) {
            0.0
        } else {
            super::number(js, &js.get_object_static(&append, "2")?)
        };
        // One native-order byte span per window. Ordinals are safe JS
        // integers, not offsets truncated to 32 bits.
        let mut ordinal = start;
        let mut sequences = Vec::new();
        while ordinal < end {
            sequences.extend_from_slice(&(base + ordinal + 1.0).to_ne_bytes());
            ordinal += 1.0;
        }
        let reply = js.invoke(
            &read,
            &js.undefined(),
            &[
                js.number(start),
                js.number(end),
                js.own_bytes(sequences)?,
                self.ids.clone(),
                source,
                append,
            ],
        )?;
        let text = js.text(&js.get_static(&reply, "packet")?).unwrap_or_default();
        let packet: Value = serde_json::from_str(&crate::js_json_utf16::encode(&text))
            .map_err(|_| js.error("TypeError", "Invalid history window"))?;
        let rows = packet
            .as_array()
            .ok_or_else(|| js.error("TypeError", "Invalid history rows"))?;
        if !rows.is_empty() {
            sync_policy::agent(js, "historyTextBatch", &packet, |_, _| Ok(Value::Null))?;
            let sequences = js.call_static(&reply, "publish", &[])?;
            js.call_static(&self.index, "recordWindow", &[sequences])?;
            sizes.extend(
                rows.iter()
                    .map(|row| row.get(4).and_then(Value::as_f64).unwrap_or_default()),
            );
        }
        Ok(Some(reply))
    }
}
