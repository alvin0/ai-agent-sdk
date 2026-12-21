//! observability-node host effects: journal appends, runtime journal disk callbacks and fault
//! mapping, filesystem tasks, the exact-wire and request loggers, and the runtime JSONL exporter.
//! Node's filesystem, path and crypto functions arrive through `hooks`.

mod append;
mod disk;
mod exporter;
mod filesystem;
mod loggers;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(inputs, index);
    match action {
        "appendLine" => append::append_line(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "diskEffects" => disk::effects(js, &hooks, at("0")?, at("1")?),
        "journalFault" => disk::fault(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "filesystemTask" => filesystem::task(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "wireLogger" => loggers::wire(js, &hooks, at("0")?),
        "requestLogger" => loggers::request(js, &hooks, at("0")?),
        "combineLoggers" => loggers::combine(js, &hooks, at("0")?),
        "runtimeExporter" => exporter::exporter(js, &hooks, at("0")?),
        "recoverRuntimeObservation" => exporter::recover(js, &hooks, at("0")?),
        _ => Err(js.error("TypeError", "Unknown node observation operation")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}
