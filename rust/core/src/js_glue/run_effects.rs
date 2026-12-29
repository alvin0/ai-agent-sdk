//! Decisions at the run engine's host callback boundary.
use super::{Js, JsResult, Type};
mod accounting;
mod capabilities;
pub(super) mod compact;
mod control;
pub(super) mod embedding;
mod engine;
pub(super) use engine::{root_correlation, sources};
mod estimate;
mod hooks;
mod lifecycle;
mod live;
mod memory;
mod model;
mod observation;
mod projection;
mod question;
mod receipts;
mod recovery;
mod resolver;
mod stream;
mod turn_ports;

/// How long cancelled work gets to settle when the caller states no limit.
const TEARDOWN_MS: f64 = 30_000.0;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    match js.text(&js.get_static(args, "0")?).as_deref() {
        Some("turnRefusal") => turn_ports::refusal(js, args),
        Some("turnCatalog") => turn_ports::catalog(js, args),
        Some("attachTurn") => turn_ports::attach(js, args),
        Some("releaseTurn") => turn_ports::release(js, args),
        Some("constructRegistry") => projection::registry(js, args),
        Some("observationStart") => observation::start(js, args),
        Some("observationScope") => observation::scope(js, args),
        Some("turnEvents") => accounting::publish(js, args),
        Some("turnFailure") => accounting::fail(js, args),
        Some("section") => receipts::section(js, args),
        Some("usage") => receipts::usage(js, args),
        Some("question") => question::run(js, args),
        Some("admitWave") => lifecycle::admission::admit(js, args),
        Some("sectionContext") => receipts::section_context(js, args),
        Some("resolveSection") => resolver::resolve(js, args),
        Some("unknownHost") => Err(js.error("TypeError", "Unknown run host kind")),
        Some("estimate") => estimate::start(js, args),
        Some("checkpointModelFailure") => {
            let failure = js.invoke(
                &js.get_static(args, "3")?,
                &js.undefined(),
                &[js.get_static(args, "2")?],
            )?;
            js.record_static(&[
                ("kind", js.string("checkpointModel")),
                ("id", js.get_static(args, "1")?),
                ("failure", failure),
            ])
        }
        Some("memoryDescriptor") => memory::descriptor(js, args),
        Some("openObservation") => observation::open_run(js, args),
        Some("programContexts") => receipts::program(js, args),
        Some("beforeStep") => receipts::before_step(js, args),
        Some("missingArgument") => Err(js.error(
            "Error",
            if js.truthy(&js.get_static(args, "1")?) {
                "Unknown tool argument capability"
            } else {
                "Unknown around-tool capability"
            },
        )),
        Some("control") => control::perform(js, args),
        Some("settleControl") => control::settle(js, args),
        Some("controlResult") => control::complete(js, args),
        Some("checkpoint") => capabilities::checkpoint(js, args),
        Some("checkpointFailure") => capabilities::checkpoint_failure(js, args),
        Some("checkpointedModel") => capabilities::model(js, args),
        Some("spill") => capabilities::spill(js, args),
        Some("maintain") => Err(js.error("Error", "Missing compaction capability")),
        Some("memory") => memory::complete(js, args),
        Some("performMemory") => memory::perform(js, args),
        Some("recoverSession") => recovery::recover(js, args),
        key => runtime(js, args, key),
    }
}
fn runtime<J: Js>(js: J, args: &J::Value, key: Option<&str>) -> JsResult<J> {
    match key {
        Some(
            "cursor" | "outstanding" | "drainResult" | "issue" | "bindEffects" | "waveGrant" | "slotGrant"
            | "requestStages" | "leadSchemas" | "injectTurn" | "hasTurnInput" | "snapshotTurnInput" | "linkedMemory"
            | "sessionImages" | "endLifecycle" | "publication",
        ) => engine::start(js, args, key),
        Some("streamQueue") => stream::queue(js, args),
        Some("rejectedReport") => stream::rejected(js, args),
        Some(key @ ("abortStream" | "sealStream" | "stopStream")) => stream::failure(js, args, key),
        Some("inheritedChunk") => model::inherited_chunk(js, js.get_static(args, "1")?),
        Some("adapterProbe") => engine::routing::probe(js, args),
        Some("modelSource") => engine::routing::decide(js, args),
        Some("accountingStop") => engine::routing::accounting(js, args),
        Some("modelEnd") => engine::routing::ending(js, args),
        Some("modelOutcome") => model::outcome(js, args),
        Some("embedding") => embedding::dispatch(js, args),
        Some("lifecycleAdmission") => hooks::lifecycle_admission(js, args),
        Some("prepareToolSources") => hooks::sources(js, args),
        Some("callback") => hooks::immediate(js, args),
        Some("startEstimate") => estimate::estimate(js, args),
        Some("modelTeardown") => hooks::teardown(js, args),
        _ => Err(js.error("Error", "Unknown run effect receipt")),
    }
}
