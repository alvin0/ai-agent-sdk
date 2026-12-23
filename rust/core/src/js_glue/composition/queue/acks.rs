//! Which queued entries one exporter's checkpoint row settles.

use super::{Js, JsResult};

/// Entries one exporter's row settles: every entry once the row is terminal,
/// otherwise the events and runs whose ids the exporter accepted.
pub(super) fn acknowledged<J: Js>(
    js: J,
    entries: &J::Value,
    delivery: &J::Value,
    terminal: bool,
) -> JsResult<J, Vec<J::Value>> {
    let entries = js.elements(entries)?;
    if terminal {
        return Ok(entries);
    }
    let events = js.get_static(delivery, "acceptedEventIds")?;
    let runs = js.get_static(delivery, "acceptedRunIds")?;
    let empty = |ids: &J::Value| -> JsResult<J, bool> { Ok(js.numeric(&js.get_static(ids, "length")?) == Some(0.0)) };
    if empty(&events)? && empty(&runs)? {
        return Ok(Vec::new());
    }
    let events = js.new_instance("Set", &[events])?;
    let runs = js.new_instance("Set", &[runs])?;
    let mut accepted = Vec::new();
    for entry in entries {
        let ids = if js.text(&js.get_static(&entry, "kind")?).as_deref() == Some("event") {
            &events
        } else {
            &runs
        };
        if js.truthy(&js.call_static(ids, "has", &[js.get_static(&entry, "id")?])?) {
            accepted.push(entry);
        }
    }
    Ok(accepted)
}
