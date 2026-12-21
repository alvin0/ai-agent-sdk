use super::{embedding_manager, embedding_observation, embedding_options, embedding_registry, embedding_usage};
use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::Value;

pub(super) fn dispatch(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    match operation {
        "embeddingConcurrency"
        | "embeddingCacheOptions"
        | "embeddingFallback"
        | "embeddingIdentifier"
        | "embeddingPreparedIdentity"
        | "embeddingPluginDefinition"
        | "embeddingPlannerBounds"
        | "embeddingIterator"
        | "embeddingRetryOptions"
        | "embeddingCacheKeyFields"
        | "embeddingPluginSelection"
        | "embeddingMethods" => embedding_options::dispatch(operation, input, effect),
        "embeddingTerminalStatus"
        | "embeddingSafeFailure"
        | "embeddingObservationParent"
        | "embeddingObservationStart"
        | "embeddingObservationEnd"
        | "embeddingWarning" => embedding_observation::dispatch(operation, input, effect),
        "embeddingActivateProviders" => {
            effect("generation", Value::Null)?;
            effect("embedding", Value::Null)
        }
        "embeddingUsageAggregate" => embedding_usage::aggregate(effect),
        "embeddingManagerKey" => embedding_manager::capture_key(input, effect),
        "embeddingMissing" => embedding_registry::missing(effect),
        "embeddingHandleCapacity" => embedding_manager::capacity(input),
        "embeddingHandleOptions" => embedding_manager::capture(input, effect),
        "embeddingHandleKey" => embedding_manager::key(input),
        "embeddingModels" => embedding_registry::models(effect),
        "embeddingRegistration" => embedding_registry::register(input, effect),
        "embeddingDispose" => embedding_registry::remove(input, effect),
        "embeddingRouteIndex" => Ok(embedding_registry::index(input)),
        "embeddingRoutes" => Ok(embedding_registry::routes(input)),
        "embeddingResolve" => Ok(embedding_registry::resolve(input)),
        _ => Err(policy_fault("Error", "Unknown composition embedding operation")),
    }
}
