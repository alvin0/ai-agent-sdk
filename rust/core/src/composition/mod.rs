//! Portable decisions and host-effect sequences for composed runtimes.

mod activation;
pub use activation::{ComponentCloseError, ComponentCloseReport, ComponentCloseStatus};
mod admission;
pub mod registry;
mod routes;
pub use admission::{Admission, CloseReport, RuntimeUsage};
pub use routes::{RegistrationError, RouteMap};
pub(crate) mod author;
mod bounded;
mod checkpoint;
mod common;
pub(crate) mod credential_definition;
pub mod credentials;
mod delivery;
mod delivery_validation;
mod embedding_manager;
pub(crate) mod embedding_observation;
mod embedding_options;
mod embedding_policy;
mod embedding_registry;
mod embedding_state;
mod embedding_usage;
mod exporter;
pub(crate) mod failover;
pub use failover::plugin as failover_plugin;
pub mod login;
pub use failover::{
    Candidate, Failover, FailoverEvent, FailoverMember, FailoverPolicy, default_failover_cooldown,
    default_should_failover,
};
pub mod facade_constants;
mod integration;
pub(crate) use integration::record::IntegrationLog;
pub use integration::record::{IntegrationOperation, IntegrationStatus, InvalidIntegrationEvidence, OperationEvidence};
mod lifecycle;
pub use lifecycle::{lease_transition, runtime_transition};
pub(crate) mod logger;
mod memory;
pub(crate) mod native_tools;
pub(crate) mod observation;
pub mod observation_port;
mod options;
mod provider;
pub use provider::ModelTarget;
mod queue;
mod resource;
pub mod retry;
mod runtime;
mod session;
pub(crate) const RUN_FAILED: &str = "Agent run did not complete";
/// Only the message of an explicit lifecycle stop may replace the public failure text.
pub(crate) fn run_failure_message<T>(stop: Option<T>, render: impl FnOnce(&'static str) -> T) -> T {
    stop.unwrap_or_else(|| render(RUN_FAILED))
}

mod session_events;
mod structured_output;
pub(crate) mod tool_source;

pub(crate) use common::counter as observation_counter;

use crate::io::bridge::{PolicyEffect, PolicyResult, run_policy};
use serde_json::Value;

pub use checkpoint::{Attempt, run_checkpoint};
pub(crate) use checkpoint::{boundary_rank, open_status};
pub use embedding_state::EmbeddingState;
pub use exporter::{run_exporters, task};
pub use memory::run as run_memory;
pub use queue::Queue;
pub use runtime::{close as close_runtime, startup as start_runtime};
pub use session::admit_runtime_session;
pub use session_events::{delta_type, tool_result_status};

pub fn binding(
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, &str) -> Result<String, String>,
) -> serde_json::Result<String> {
    run_policy(operation, input, effect, dispatch)
}

pub fn dispatch(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    if operation.starts_with("embedding") {
        return embedding_policy::dispatch(operation, input, effect);
    }
    match operation {
        "agentAuthorRoute" => author::route(effect),
        "agentStructuredOutput" => structured_output::capture(effect),
        "providerActivation" => activation::dispatch(input),
        "boundedDeadline" => bounded::dispatch(input, effect),
        "exporterIdentities" => exporter::identities(effect),
        "exporterMetadata" => exporter::metadata(effect, input),
        "exporterMethods" => exporter::methods(effect, input),
        "integrationCompleteness" => integration::completeness(effect),
        "integrationEvidence" => integration::validate(input),
        "runtimeQuiescence" => Ok(lifecycle::report(input)),
        "memoryResume" => memory::resume(input),
        "memoryRevision" => memory::revision(effect, input),
        "toolSourceDefinition" => tool_source::validate(input, effect),
        "toolSources" => tool_source::sources(effect),
        "toolSourceSnapshots" => tool_source::snapshot(input, effect),
        "capabilityPreflight" => runtime::preflight(effect),
        "queueLimits" => queue::limits(effect),
        "queueAdmit" => queue::admit(input, effect),
        "deliveryResource" => resource::prepare(effect),
        "deliveryAck" => delivery_validation::acknowledge(input),
        "deliveryStage" => delivery_validation::stage(input, effect),
        "deliveryStageFailure" => delivery_validation::stage_failure(input, effect),
        "checkpointValidate" => checkpoint::validate(input, effect),
        "checkpointClosed" => Ok(checkpoint::closed(input)),
        "checkpointFinish" => checkpoint::finish(input),
        "checkpointReportStatus" => Ok(checkpoint::report_status(input)),
        "checkpointWeakerBoundary" => Ok(checkpoint::weaker_boundary(input)),
        "deliveryBatch" => delivery::batch(input, effect),
        "observationExtensionIds" => delivery::extension_ids(input, effect),
        "preflightFailure" => Ok(common::preflight_failure(input)),
        "observationCounter" => {
            let number = |index| input.get(index).and_then(Value::as_f64).unwrap_or(f64::NAN);
            Ok(serde_json::json!(common::counter(number(0usize), number(1usize))))
        }
        "credentialSourceDefinition" | "credentialStoreDefinition" => credential_definition::capture(operation, effect),
        "terminalDelivery" => observation::terminal_delivery(input),
        "observationCheckpoint" => observation_port::plan(input),
        "observationDelivered" => observation_port::complete(input),
        "observationProcess" => {
            let count = input.as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or_default();
            observation_port::process_event(count, effect)
        }
        "catalogAvailable" => Ok(serde_json::json!(matches!(
            input.as_str(),
            Some("static" | "fresh" | "empty")
        ))),
        "retireTeam" => Ok(serde_json::json!(input.as_u64().is_some_and(|count| count > 1024))),
        "observationMode" => observation::mode(input),
        "observationHealth" => Ok(observation::health(input)),
        "observationSnapshot" => Ok(observation::snapshot(input)),
        _ => configuration(operation, input, effect),
    }
}

fn configuration(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "definitionRoutes" => provider::definition_routes(input),
        "definitionTarget" => provider::definition_target(input),
        "runtimeCloseOrder" => Ok(serde_json::json!(runtime::order(input.clone())?)),
        "runtimeCloseExpired" => Ok(Value::Bool(runtime::expired(input))),
        "startupAdmission" => Ok(runtime::admit(input).unwrap_or(Value::Null)),
        "startupFailure" => Ok(serde_json::json!({"failureCode":"CAPABILITY_STARTUP_FAILED",
            "stage":"activation","reason":"failed"})),
        "startupRollback" => Ok(Value::Array(
            runtime::rollback(input.as_u64().unwrap_or_default())
                .map(Value::from)
                .collect(),
        )),
        "providerMetadata" => provider::metadata(input, effect),
        "providerPreflight" => provider::preflight(input, effect),
        "captureModelTarget" => provider::capture_target(input, effect),
        "resolveModelTarget" => provider::resolve_target(input, effect),
        "providerTopology" => Ok(provider::topology(input)),
        "runtimeLoggerContext" => logger::context(input),
        "runtimeLogMessage" => logger::message(input),
        "runtimeLogDecision" => logger::decision(input),
        "nativeToolConfig" => native_tools::tool(input),
        "nativeToolChoice" => native_tools::choice(input),
        _ => options::dispatch(operation, input, effect),
    }
}

fn bounded_text(value: &Value, limit: usize) -> Option<&str> {
    let text = value.as_str()?;
    string_is_bounded(text, limit).then_some(text)
}

pub(crate) fn string_is_bounded(text: &str, limit: usize) -> bool {
    let (_, bytes) = crate::js_json_utf16::text_size(text);
    let units = crate::js_json_utf16::units(text);
    !units.is_empty()
        && bytes <= limit
        && !units
            .first()
            .is_some_and(|&unit| crate::js_text::is_js_whitespace(unit))
        && !units.last().is_some_and(|&unit| crate::js_text::is_js_whitespace(unit))
}
