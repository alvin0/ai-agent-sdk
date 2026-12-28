use super::{Flow, Js, JsResult};
use crate::js_glue::history_host::linked::{Link, link};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    // The worker port lives only as long as the drive. Keep the original host for reads after close.
    pub(super) fn worker_store(&self, cell: &J::Value, history: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.nullish(&history) || js.truthy(&self.h("callerJournal", from_ref(&history))?) {
            return Ok(());
        }
        let rows = js.call_static(&history, "entries", &[])?;
        let store = js.record_static(&[
            ("owner", history.clone()),
            ("host", js.get_static(&history, "host")?),
            ("start", js.get_static(&rows, "length")?),
        ])?;
        link(
            js,
            &js.get_static(&self.host, "linkedHistoryHost")?,
            Link {
                port: self.worker_data(cell)?,
                rows,
                offset: 0.0,
                policy: js.call_static(&history, "imageRetentionPolicy", &[])?,
                owner: history,
                successor: None,
            },
        )?;
        js.set_static(cell, "workerStore", &store)
    }
    pub(super) fn publish_history(&self, cell: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let store = js.get_static(cell, "workerStore")?;
        if js.is_undefined(&store) {
            return Ok(());
        }
        let [owner, host, start] = js.read_slots(&store, ["owner", "host", "start"])?;
        let rows = js.call_static(&owner, "entries", &[]);
        js.set_static(&owner, "host", &host)?;
        let added = js.call_static(&rows?, "slice", &[start])?;
        if js.truthy(&js.get_static(&added, "length")?) {
            js.call_static(&host, "appendBatch", &[added])?;
        }
        Ok(())
    }
}
