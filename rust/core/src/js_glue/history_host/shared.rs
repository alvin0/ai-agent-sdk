//! Turn and session entry points share one Rust journal for each public History.
use super::linked::{Link, link};
use super::{Js, JsResult, initial, number};
use crate::js_glue::image_retention_options::engine_images;

/// The journal continues the counts of the History that it now serves.
fn carried<J: Js>(js: J, [api, owner, policy]: [&J::Value; 3]) -> JsResult<J> {
    if js.is_undefined(policy) {
        return Ok(js.undefined());
    }
    let images = engine_images(js, policy, &js.call_static(api, "imagePlaceholderHandle", &[])?)?;
    let report = js.call_static(owner, "imageRetentionSnapshot", &[])?;
    for (kind, count, bytes) in [
        ("requested", "requestImagesPruned", "requestBytesSaved"),
        ("persisted", "persistedImagesPruned", "persistedBytesSaved"),
    ] {
        let counts = [
            ("images", js.get_static(&report, count)?),
            ("saved", js.get_static(&report, bytes)?),
        ];
        js.set_static(&images, kind, &js.record_static(&counts)?)?;
    }
    Ok(images)
}

/// Leave overridden methods on the original store and give the run a separate journal.
pub(super) fn share<J: Js>(js: J, api: &J::Value, args: &J::Value) -> JsResult<J> {
    let [owner, constructor] = js.read_slots(args, ["2", "3"])?;
    let histories = js.get_static(api, "histories")?;
    let record = js.call_static(&histories, "get", std::slice::from_ref(&owner))?;
    if js.is_undefined(&record) {
        return Ok(js.undefined());
    }
    let port = js.get_static(&record, "port")?;
    if !js.truthy(&js.call_static(api, "ownsHistoryState", std::slice::from_ref(&owner))?) {
        let entries = js.call_static(&owner, "entries", &[])?;
        let restored = js.record_static(&[("version", js.number(1.0)), ("entries", entries)])?;
        let packet = js.record_static(&[
            ("limits", js.get_static(&record, "limits")?),
            ("restored", restored),
            ("callerHistory", js.number(0.0)),
        ])?;
        let port = js.construct(&constructor, &[js.stringify(packet)?])?;
        js.set_static(&port, "callerHistory", &owner)?;
        return Ok(port);
    }
    if !js.is_undefined(&port) {
        return Ok(port);
    }
    if !js.truthy(&js.opt_get_static(&js.descriptor(&owner, &js.string("host"))?, "writable")?) {
        return Ok(js.undefined());
    }
    let limits = js.get_static(&record, "limits")?;
    let policy = js.call_static(&owner, "imageRetentionPolicy", &[])?;
    let initial = initial::take(js, &record)?;
    let (journal, entries, offset) = if js.is_undefined(&initial) {
        let entries = js.call_static(&owner, "entries", &[])?;
        let restored = js.record_static(&[("version", js.number(1.0)), ("entries", entries.clone())])?;
        if !js.truthy(&js.call_static(api, "isLossless", std::slice::from_ref(&restored))?) {
            return Ok(js.undefined());
        }
        let images = carried(js, [api, &owner, &policy])?;
        let packet = js.record_static(&[("limits", limits), ("images", images), ("restored", restored)])?;
        let packet = js.stringify(packet)?;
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
            policy,
            successor: None,
        },
    )?;
    js.set_static(&record, "port", &journal)?;
    Ok(journal)
}
