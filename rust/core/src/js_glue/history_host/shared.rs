//! Turn and session entry points share one Rust journal for each public History.
use super::linked::{Link, link};
use super::{Js, JsResult, number};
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
fn attach<J: Js>(js: J, [owner, constructor, limits, restored]: [J::Value; 4]) -> JsResult<J> {
    let packet = js.record_static(&[
        ("limits", limits),
        ("restored", restored),
        ("callerHistory", js.number(0.0)),
    ])?;
    let port = js.construct(&constructor, &[js.stringify(packet)?])?;
    js.set_static(&port, "callerHistory", &owner)?;
    Ok(port)
}

pub(super) fn share<J: Js>(js: J, api: &J::Value, args: &J::Value) -> JsResult<J> {
    let [owner, constructor, limits, caller] = js.read_slots(args, ["2", "3", "4", "5"])?;
    if js.truthy(&caller) {
        let entries = js.call_static(&owner, "entries", &[])?;
        let restored = js.record_static(&[("version", js.number(1.0)), ("entries", entries)])?;
        return attach(js, [owner, constructor, limits, restored]);
    }
    let [policy, initial] = js.read_slots(args, ["6", "7"])?;
    let (journal, entries, offset) = if js.is_undefined(&initial) {
        let entries = js.call_static(&owner, "entries", &[])?;
        let restored = js.record_static(&[("version", js.number(1.0)), ("entries", entries.clone())])?;
        if !js.truthy(&js.call_static(api, "isLossless", std::slice::from_ref(&restored))?) {
            // Structured clones may contain Maps, Dates or explicit undefined.
            // The index needs only the wire projection. Keep the authoritative
            // entries and future appends in the original History.
            return attach(js, [owner, constructor, limits, restored]);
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
    Ok(journal)
}
