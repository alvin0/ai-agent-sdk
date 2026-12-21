//! `coreJsGlue('coreSurface', [action, inputs, hooks])`: core facades whose logic lives here,
//! with the TypeScript values they need passed in `hooks`.

mod board;
mod delivery;
mod policy;
mod program;
pub(super) mod usage;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let inputs = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "deliveryBatch" => delivery::create(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "envelopeBytes" => delivery::envelope_bytes(js, &hooks, &at("0")?),
        "isPreparedBatch" => js.call(&js.get(&hooks, "prepared")?, "has", &[at("0")?]),
        "lifecycleHookOptions" => policy::lifecycle_hooks(js, &hooks, &at("0")?),
        "contextSections" => policy::context_sections(js, &hooks, at("0")?),
        "agentCallbacks" => policy::callbacks(js, &hooks, &js.text(&at("1")?).unwrap_or_default(), at("0")?),
        "programHost" => program::create(js, hooks, at("0")?, at("1")?),
        "readUsage" => usage::read_usage(js, at("0")?),
        "freezeUsage" => usage::freeze_usage(js, at("0")?),
        "usageWarning" => usage::usage_warning(js, &hooks, &at("0")?, &at("1")?),
        "truncatedIndexes" => usage::truncated_indexes(js, &at("0")?, &at("1")?),
        "truncationWarnings" => usage::truncation_warnings(js, &hooks, at("0")?, &at("1")?),
        "aggregateUsage" => usage::aggregate(js, &hooks, at("0")?),
        "configureBoard" => board::configure(js, &hooks, at("0")?, &at("1")?),
        "boardCallbacks" => board::callbacks(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?, at("4")?]),
        "rehydrateTeamFault" => board::rehydrate(js, &hooks, at("0")?),
        "boardCommand" => board::command(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "boardChange" => board::change(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        _ => Err(js.error("TypeError", "Unknown core surface operation")),
    }
}

pub(super) fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

pub(super) fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}
