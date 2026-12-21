use super::{Js, JsResult, Type, content::SimpleMessage, sync_policy};
use serde_json::{Value, json};

const SIZE: usize = 512;

// Use the same detached text reader and canonical batch policy for an
// individual append, without allocating storage for an entire window.
pub(in crate::js_glue) fn admit_one<J: Js>(
    js: J,
    state: &J::Value,
    row: &J::Value,
    (native, reader): (bool, J::Value),
) -> JsResult<J, ()> {
    if let Some(mut batch) = Batch::new(js, state, (native, reader))?
        && !js.is_undefined(&batch.capture)
        && batch.enqueue_captured(row, None)?
    {
        return batch.flush();
    }
    super::admit(js, row, state, (None, native)).map(drop)
}

pub(in crate::js_glue) struct Batch<J: Js> {
    pub(super) js: J,
    simple: SimpleMessage<J>,
    pub(super) capture: J::Value,
    pub(super) rows: Vec<[J::Value; 4]>,
    append: J::Value,
    user: J::Value,
    pub(super) ids: J::Value,
    pub(super) index: J::Value,
}

impl<J: Js> Batch<J> {
    pub(in crate::js_glue) fn new(
        js: J,
        state: &J::Value,
        (enabled, capture): (bool, J::Value),
    ) -> JsResult<J, Option<Self>> {
        if !enabled {
            return Ok(None);
        }
        Ok(Some(Self {
            js,
            simple: SimpleMessage::new(js)?,
            capture: js.invoke(&capture, &js.undefined(), &[])?,
            rows: Vec::new(),
            append: js.string("append"),
            user: js.string("user"),
            ids: js.get_static(state, "messageIds")?,
            index: js.get_static(state, "index")?,
        }))
    }

    pub(super) fn enqueue(&mut self, entry: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if !js.is_undefined(&self.capture) {
            return self.enqueue_captured(entry, None);
        }
        if !js.equal(&js.get_static(entry, "surfaceOp")?, &self.append) {
            return Ok(false);
        }
        let event = js.get_static(entry, "event")?;
        if !js.equal(&js.get_static(&event, "kind")?, &self.user) {
            return Ok(false);
        }
        let Some([id, role]) = self.simple.inspect(&js.get_static(&event, "message")?, false)? else {
            return Ok(false);
        };
        self.queue(js.get_static(entry, "seq")?, id, role)
    }

    pub(super) fn enqueue_snapshot(&mut self, entry: &J::Value, index: u32) -> JsResult<J, bool> {
        if self.js.is_undefined(&self.capture) {
            return Ok(false);
        }
        self.enqueue_captured(entry, Some(f64::from(index) + 1.0))
    }

    fn enqueue_captured(&mut self, entry: &J::Value, seq: Option<f64>) -> JsResult<J, bool> {
        let js = self.js;
        let fields = js.invoke(&self.capture, &js.undefined(), std::slice::from_ref(entry))?;
        if js.is_undefined(&fields) {
            return Ok(false);
        }
        let actual = js.get_object_static(&fields, "0")?;
        if seq.is_some_and(|seq| js.numeric(&actual) != Some(seq)) {
            return Ok(false);
        }
        let id = js.get_object_static(&fields, "1")?;
        let role = js.get_object_static(&fields, "2")?;
        if js.type_of(&id) != Type::String || js.type_of(&role) != Type::String {
            return Ok(false);
        }
        self.queue(actual, id, role)
    }

    fn queue(&mut self, seq: J::Value, id: J::Value, role: J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let seen = js.call_static(&self.ids, "has", std::slice::from_ref(&id))?;
        self.rows.push([seq, id, role, seen]);
        if self.rows.len() == SIZE {
            self.flush()?;
        }
        Ok(true)
    }

    pub(in crate::js_glue) fn flush(&mut self) -> JsResult<J, ()> {
        if self.rows.is_empty() {
            return Ok(());
        }
        let js = self.js;
        let rows = std::mem::take(&mut self.rows);
        let metadata = self.metadata(&rows)?;
        sync_policy::agent(js, "historyTextBatch", &metadata, |_, _| Ok(Value::Null))?;
        let mut seqs = Vec::with_capacity(rows.len());
        for [seq, id, _, _] in rows {
            seqs.push(seq);
            js.call_static(&self.ids, "add", &[id])?;
        }
        js.call_static(&self.index, "recordMessages", &[js.array(&seqs)?])?;
        Ok(())
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "checked journal sequence"
    )]
    fn metadata(&self, rows: &[[J::Value; 4]]) -> JsResult<J, Value> {
        let js = self.js;
        let direct: Option<Vec<_>> = rows
            .iter()
            .map(|[seq, id, role, seen]| {
                let seq = js.numeric(seq)?;
                let id = js.text(id)?;
                let role = js.text(role)?;
                if js.type_of(seen) != Type::Boolean
                    || !id.is_ascii()
                    || !role.is_ascii()
                    || !(1.0..=f64::from(u32::MAX)).contains(&seq)
                    || seq.fract() != 0.0
                {
                    return None;
                }
                Some(json!([seq as u64, id, role, js.truthy(seen)]))
            })
            .collect();
        if let Some(direct) = direct {
            return Ok(Value::Array(direct));
        }
        // Preserve UTF-16 code units that cannot be represented directly by a Rust string.
        let metadata = rows.iter().map(|row| js.array(row)).collect::<JsResult<J, Vec<_>>>()?;
        sync_policy::encode(js, js.array(&metadata)?)
    }
}
