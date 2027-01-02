//! Model runtime orchestration, driven by application-owned adapters.

mod call;
mod model_port;
pub use model_port::model_call_packet;
pub(crate) mod config;
pub mod decision_codes;
pub(crate) mod discover;
mod input;
pub mod plugin;
mod plugin_binding;
pub mod policy;
mod raw;
pub mod registry;
mod stream;
pub(crate) use stream::timer_delay;

pub use call::run_call;
pub use discover::{Discovery, cooldown, discover};
pub use raw::{adapter_failure_kind, close_adapter};
pub use stream::{StreamPlan, run_stream};

use crate::io::{
    Value,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Plan {
    Call,
    CloseAdapter,
    Discovery { operation: Discovery, order: Vec<u32> },
    Stream { stream: StreamPlan },
}

pub fn task(input: &str, effects: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    Ok(BridgeTask::new(effects, |host, signal| async move {
        let emit = async |value| host.emit(value, &signal).await.map_err(callback_error);
        match input {
            Plan::CloseAdapter => {
                return close_adapter(&host, &signal, 30_000)
                    .await
                    .map(Value::Bool)
                    .map_err(callback_error);
            }
            Plan::Call => run_call(&host, &signal, emit).await?,
            Plan::Stream { stream } => run_stream(&host, stream, &signal, emit).await?,
            Plan::Discovery { operation, order } => return discover(&host, &signal, operation, order).await,
        }
        Ok(Value::Null)
    })
    .with_js_utf16(false))
}

pub fn dispatch_policy(
    operation: &str,
    input: &Value,
    host: &mut crate::io::bridge::PolicyEffect<'_>,
) -> crate::io::bridge::PolicyResult {
    match operation {
        "retryConfig" => config::retry(input, host),
        "installPlugin" => plugin_binding::install(host),
        "pluginAdmission" => plugin_binding::admit(input),
        "preparedDefault" => plugin_binding::defaults(input),
        "dispatchPrepared" => plugin_binding::dispatch(input, host),
        "uninstallPlugin" => plugin_binding::uninstall(host),
        "adapterFailure" => Ok(raw::failure(input)),
        "registryPositive" => registry::positive(
            input.get("value").unwrap_or(&Value::Null),
            input.get("label").and_then(Value::as_str).unwrap_or_default(),
        ),
        "modelInputError" => input::error(input, host),
        "invalidAdapterMetadata" => registry::invalid_metadata(input),
        "registrationRoute" => plugin_binding::registration_route(input),
        "registryAdapter" => registry::adapter_info(input, host),
        "registryDefaults" => registry::defaults(host),
        _ => Err(crate::io::bridge::policy_fault("Error", "unknown model runtime policy")),
    }
}

#[cfg(test)]
mod tests {
    use super::Plan;

    #[test]
    fn parses_fractional_retry_plan() -> serde_json::Result<()> {
        let input = r#"{
            "kind": "stream",
            "stream": { "kind": "retry", "always": false, "hasSignal": true,
                "cap": 1, "maxRetries": 2, "initialDelayMs": 1.5, "maxDelayMs": 10.5,
                "jitterRatio": 0.1, "retryableCodes": ["SERVER"] }
        }"#;
        let plan: Plan = serde_json::from_str(input)?;
        assert!(matches!(plan, Plan::Stream { .. }));
        Ok(())
    }
}
