//! Composition helper policies: the runtime capability preflight, embedding identity plans and
//! method capture, embedding plugin capture, and memory store and tool source definitions.
//! Host values, module state and effects arrive through `hooks`.

mod agent_definition;
mod batch;
mod definitions;
mod delivery;
mod embedding;
mod identity;
mod limiter;
mod model;
mod native_event;
mod plugin;
mod preflight;
pub(super) mod public_message;
mod startup;
mod team_options;

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let inputs = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "capabilities" => preflight::capabilities(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "providers" => preflight::providers(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "identityPlan" => preflight::identity_plan(js, &hooks, at("0")?, at("1")?),
        "embeddingMethods" => preflight::embedding_methods(js, &hooks, at("0")?, at("1")?),
        "embeddingPlugin" => plugin::capture(js, &hooks, at("0")?),
        "defineMemoryStore" => definitions::store(js, &hooks, at("0")?, false),
        "memoryBinding" => definitions::binding(js, &hooks, at("0")?),
        "defineToolSource" => definitions::tool_source(js, &hooks, at("0")?, false),
        "toolSources" => definitions::tool_sources(js, &hooks, at("0")?),
        "toolSourceError" => definitions::tool_source_error(js, &hooks, &at("0")?),
        "selectBatch" => batch::select(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "handleOptions" => embedding::handle_options(js, &hooks, at("0")?),
        "configurationError" => embedding::configuration_error(js, &hooks, at("0")?),
        "cacheKey" => embedding::cache_key(js, &hooks, at("0")?),
        "cacheRead" => embedding::cache_read(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "cacheWrite" => embedding::cache_write(js, [at("0")?, at("1")?, at("2")?]),
        "captureModelTarget" => model::capture_target(js, &hooks, at("0")?, at("1")?),
        "resolveAgentModel" => model::resolve(js, &hooks, at("0")?, at("1")?),
        "providerTopology" => model::topology(js, &hooks, &at("0")?),
        "nativeToolEvent" => native_event::native_tool_event(js, &hooks, at("0")?, at("1")?),
        "agentIdentity" => identity::assert_snapshot(js, &hooks, at("0")?),
        "agentAuthor" => agent_definition::author(js, &hooks, at("0")?),
        "agentClone" => agent_definition::clone(js, &hooks, at("0")?, at("1")?),
        "agentBind" => agent_definition::bind(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "runtimeStartup" => startup::activate(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "finalReport" => delivery::final_report(js, &hooks, [at("0")?, at("1")?, at("2")?, at("3")?]),
        "deliveryAck" => delivery::delivery_ack(js, &hooks, at("0")?, at("1")?),
        "runBatch" => limiter::run_batch(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "teamOptions" => team_options::capture(js, &hooks, at("0")?),
        _ => Err(js.error("TypeError", "Unknown composition helper operation")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.call(hooks, name, args)
}

/// `compositionPolicy(operation, input, effect, rehydrate?)`.
fn policy<J: Js>(
    js: J,
    hooks: &J::Value,
    (operation, input): (&str, J::Value),
    (effect, rehydrate): (J::Value, Option<J::Value>),
) -> JsResult<J> {
    let mut args = vec![js.string(operation), input, effect];
    args.extend(rehydrate);
    hook(js, hooks, "compositionPolicy", &args)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

/// `fault => new TypeError(fault.message)`.
fn type_fault<J: Js>(js: J) -> JsResult<J> {
    js.function(move |[fault, _, _]| js.new_instance("TypeError", &[js.get(&fault, "message")?]))
}
