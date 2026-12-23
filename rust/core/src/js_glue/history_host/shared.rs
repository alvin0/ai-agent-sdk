//! Turn and session entry points share one Rust journal for each public History.
use super::linked::{Link, Successor, link};
use super::{Js, JsResult, initial, number};

/// Return the shared journal, or nothing when the application changed the
/// state methods, storage or retention of its History.
pub(super) fn share<J: Js>(js: J, api: &J::Value, args: &J::Value) -> JsResult<J> {
    let [owner, constructor] = js.read_slots(args, ["2", "3"])?;
    let histories = js.get_static(api, "histories")?;
    let record = js.call_static(&histories, "get", std::slice::from_ref(&owner))?;
    if js.is_undefined(&record) {
        return Ok(js.undefined());
    }
    let port = js.get_static(&record, "port")?;
    if !js.is_undefined(&port) {
        return Ok(port);
    }
    if !js.truthy(&js.call_static(api, "ownsHistoryState", std::slice::from_ref(&owner))?)
        || !js.is_undefined(&js.call_static(&owner, "imageRetentionPolicy", &[])?)
        || !js.truthy(&js.opt_get_static(&js.descriptor(&owner, &js.string("host"))?, "writable")?)
    {
        return Ok(js.undefined());
    }
    let limits = js.get_static(&record, "limits")?;
    let initial = initial::take(js, &record)?;
    let (journal, entries, offset) = if js.is_undefined(&initial) {
        let entries = js.call_static(&owner, "entries", &[])?;
        let restored = js.record_static(&[("version", js.number(1.0)), ("entries", entries.clone())])?;
        if !js.truthy(&js.call_static(api, "isLossless", std::slice::from_ref(&restored))?) {
            return Ok(js.undefined());
        }
        let packet = js.stringify(js.record_static(&[("limits", limits.clone()), ("restored", restored)])?)?;
        let journal = js.construct(&constructor, &[packet])?;
        // Keep the generation a caller has already seen.
        let seen = number(js, &js.call_static(&owner, "generation", &[])?);
        let own = number(js, &js.call_static(&journal, "historyGeneration", &[])?);
        (journal, entries, seen - own)
    } else {
        let [journal, rows] = js.read_slots(&initial, ["journal", "rows"])?;
        (journal, rows, 0.0)
    };
    let port = journal.clone();
    link(
        js,
        api,
        Link {
            port,
            owner,
            rows: entries,
            offset,
            policy: js.undefined(),
            successor: Successor::Copy { limits },
        },
    )?;
    js.set_static(&record, "port", &journal)?;
    Ok(journal)
}
