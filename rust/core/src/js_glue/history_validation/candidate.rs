use crate::js_glue::{Js, JsResult, history_journal::Journals};

pub(in crate::js_glue) struct Candidate<J: Js> {
    js: J,
    bytes: J::Value,
    transfer: J::Value,
    prepare: J::Value,
    detach: J::Value,
    native: J::Value,
    limit: J::Value,
    journal: Journals<J>,
}

impl<J: Js> Candidate<J> {
    pub(in crate::js_glue) fn new(js: J, limits: &J::Value, hooks: &J::Value) -> JsResult<J, Self> {
        let journal = js.get_static(hooks, "historyJournalHooks")?;
        Ok(Self {
            js,
            bytes: js.get_static(hooks, "serializedBytes")?,
            transfer: if js.owns_slot(hooks, "transfer")? {
                js.get_static(hooks, "transfer")?
            } else {
                js.undefined()
            },
            prepare: js.get_static(hooks, "measureHistoryCandidate")?,
            detach: js.get_static(hooks, "cloneAndMeasureHistoryCandidate")?,
            native: js.get_static(&journal, "cloneForIndexing")?,
            limit: js.get_static(limits, "maxEntryBytes")?,
            journal: Journals::new(js, journal),
        })
    }

    fn seed(&self) -> JsResult<J> {
        if self.js.is_undefined(&self.transfer) {
            return Ok(self.js.undefined());
        }
        self.js.get_static(&self.transfer, "seed")
    }

    pub(in crate::js_glue) fn make(&self, fields: [J::Value; 3]) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let seed = self.seed()?;
        let prepared = if js.nullish(&seed) {
            js.invoke(&self.prepare, &js.undefined(), &fields)?
        } else {
            // A rejected capture must not become the next append's candidate.
            js.set_static(&self.transfer, "seed", &js.undefined())?;
            seed.clone()
        };
        self.check(js.get_object_static(&prepared, "1")?)?;
        let entry = js.get_object_static(&prepared, "0")?;
        let detach = js.global_value("structuredClone")?;
        if js.equal(&detach, &self.native) {
            let detached = if js.nullish(&seed) {
                js.invoke(&self.detach, &js.undefined(), &[entry, detach])?
            } else {
                seed
            };
            let bytes = self.check(js.get_object_static(&detached, "1")?)?;
            return Ok((js.get_object_static(&detached, "0")?, bytes));
        }
        let entry = self.journal.clone_with(entry, detach)?;
        let bytes = js.invoke(&self.bytes, &js.undefined(), std::slice::from_ref(&entry))?;
        Ok((entry, self.check(bytes)?))
    }

    pub(in crate::js_glue) fn resume(&self, window: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        if js.has(window, "failure")? {
            return Err(js.throw(js.get_static(window, "failure")?));
        }
        let entry = js.get_static(window, "candidate")?;
        if js.has(window, "detach")? {
            let entry = self.journal.clone_with(entry, js.get_static(window, "detach")?)?;
            let bytes = js.invoke(&self.bytes, &js.undefined(), std::slice::from_ref(&entry))?;
            return Ok((entry, self.check(bytes)?));
        }
        Ok((entry, self.check(js.get_static(window, "size")?)?))
    }

    fn check(&self, bytes: J::Value) -> JsResult<J> {
        let js = self.js;
        use crate::history::storage::{ENTRY_PREFIX, entry_too_large};
        if entry_too_large(
            js.numeric(&bytes).unwrap_or(f64::NAN),
            js.numeric(&self.limit).unwrap_or(f64::NAN),
        ) {
            let message = js.call_static(
                &js.string(ENTRY_PREFIX),
                "concat",
                &[self.limit.clone(), js.string("-byte limit")],
            )?;
            return Err(js.throw(js.new_instance("RangeError", &[message])?));
        }
        Ok(bytes)
    }
}
