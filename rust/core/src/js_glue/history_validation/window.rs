// The journal window owns IDs and byte accounting. Host references remain
// outside the metadata packet, including a detached non-text stopping row.
use super::{Js, JsResult, batch::Batch, sync_policy};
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

    /// Read one window of text rows. The host visits every row in a single
    /// call, so a batch costs a fixed number of crossings per 512 rows.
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
        let base = if js.is_undefined(&append) {
            js.number(0.0)
        } else {
            js.get_object_static(&append, "2")?
        };
        let ids = self.ids.clone();
        let args = [js.number(start), js.number(end), base, ids, source, append];
        let reply = js.call_static(&self.capture, "readWindow", &args)?;
        let text = js.text(&js.get_static(&reply, "packet")?).unwrap_or_default();
        let packet: Value = serde_json::from_str(&crate::js_json_utf16::encode(&text))
            .map_err(|_| js.error("TypeError", "Invalid history window"))?;
        let rows = packet
            .as_array()
            .ok_or_else(|| js.error("TypeError", "Invalid history rows"))?;
        if !rows.is_empty() {
            sync_policy::agent(js, "historyTextBatch", &packet, |_, _| Ok(Value::Null))?;
            js.call_static(&reply, "publish", &[])?;
            let mut sequences = Vec::with_capacity(rows.len() * 4);
            for row in rows {
                let seq = row
                    .get(0)
                    .and_then(Value::as_u64)
                    .and_then(|seq| u32::try_from(seq).ok());
                let seq = seq.ok_or_else(|| js.error("RangeError", "Invalid history window"))?;
                sequences.extend_from_slice(&seq.to_ne_bytes());
                sizes.push(row.get(4).and_then(Value::as_f64).unwrap_or_default());
            }
            js.call_static(&self.index, "recordWindow", &[js.own_bytes(sequences)?])?;
        }
        Ok(Some(reply))
    }
}
