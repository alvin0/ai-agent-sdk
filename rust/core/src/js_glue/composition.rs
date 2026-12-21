mod activation;
mod agent_options;
pub(super) mod author;
mod catalog;
mod credential_definition;
mod delivery;
mod diagnostics;
mod embedding_input;
mod embedding_manager;
mod embedding_observation;
mod embedding_registry;
mod embedding_retry;
pub(super) use embedding_retry::RetryJob;
mod exporter_lifecycle;
mod failover;
mod logger;
mod memory_identity;
mod memory_run;
mod native_tools;
mod observation_extensions;
mod observation_port;
mod operations;
mod options;
mod owner;
mod preflight;
mod provider_definition;
mod provider_preflight;
mod queue;
mod registry_stream;
mod session;
mod session_binding;
mod session_config;
mod session_events;
mod session_results;
mod store;
mod team;
mod tool_snapshot;

use super::{Js, JsResult, Type};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "compositionAgentOptions" => agent_options::capture(js, args),
        "compositionSession" => session::create(js, args, js.get(args, "4")?),
        "compositionTeam" => team::create(js, args),
        "compositionDelivery" => delivery::dispatch(js, args),
        "compositionQueue" => queue::create(js, args),
        "compositionQueueStore" => store::create(js, args),
        "compositionRegistryStream" => registry_stream::create(js, args),
        "compositionDiagnosticRing" => diagnostics::create(js, args),
        "compositionOperations" => operations::create(js, args),
        "compositionOptions" => options::capture(js, args),
        "compositionObservationPort" => observation_port::create(js, args),
        "compositionObservationExtensions" | "compositionIntegrationCompleteness" => {
            observation_extensions::dispatch(js, method, args)
        }
        "compositionProviderActivation" => activation::dispatch(js, args),
        "compositionModelCatalog" => catalog::create(js, args),
        "compositionLogger" => logger::create(js, args),
        "compositionMemoryRun" => memory_run::create(js, args),
        "compositionMemoryKey" => memory_identity::key(js, args),
        "compositionMemoryResume" => memory_identity::resume(js, args),
        "compositionToolSourceSnapshot" => tool_snapshot::capture(js, args),
        "compositionNativeTools" => native_tools::capture(js, args),
        "compositionConfiguredSession" => session_config::create(js, args),
        "compositionAgentBinding" => session_binding::factory(js, js.get(args, "0")?),
        "compositionSessionEvents" => session_events::handle(js, args),
        "compositionSessionResults" => session_results::dispatch(js, args),
        "compositionFailoverProvider" => failover::create(js, args),
        "compositionProviderDefinition" => provider_definition::capture(js, args),
        "compositionCredentialDefinition" => credential_definition::capture(js, args),
        "compositionExporterLifecycle" => exporter_lifecycle::create(js, args),
        "compositionEmbeddingObservation" => embedding_observation::create(js, args),
        "compositionEmbeddingRegistry" => embedding_registry::create(js, args),
        "compositionEmbeddingManager" => embedding_manager::create(js, args),
        "compositionEmbeddingRetry" => embedding_retry::create(js, args),
        "compositionExporterPreflight" => preflight::exporters(js, args),
        "compositionProviderPreflight" => provider_preflight::dispatch(js, args),
        "compositionEmbeddingInput" => embedding_input::dispatch(js, args),
        "compositionOwner" | "createCompositionOwner" => owner::dispatch(js, method, args),
        "captureTeamOptions" => capture_team_options(js, &js.get(args, "0")?),
        _ => Err(js.error("TypeError", "Unknown Core JavaScript glue method")),
    }
}

fn capture_effects<J: Js>(
    js: J,
    run: impl FnOnce(&mut crate::io::bridge::PolicyEffect<'_>) -> crate::io::bridge::PolicyResult,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    capture_effects_with::<J>(run, effect, |fault| {
        js.error(
            fault.get("name").and_then(Value::as_str).unwrap_or("Error"),
            fault
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Composition operation failed"),
        )
    })
}

fn capture_effects_with<J: Js>(
    run: impl FnOnce(&mut crate::io::bridge::PolicyEffect<'_>) -> crate::io::bridge::PolicyResult,
    mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    rehydrate: impl FnOnce(&Value) -> J::Error,
) -> JsResult<J, Value> {
    let mut errors = Vec::new();
    run(&mut |kind, input| {
        effect(kind, input).map_err(|error| {
            let handle = errors.len();
            errors.push(Some(error));
            json!({"handle": handle})
        })
    })
    .map_err(|fault| {
        fault
            .get("handle")
            .and_then(Value::as_u64)
            .and_then(|handle| usize::try_from(handle).ok())
            .and_then(|handle| errors.get_mut(handle))
            .and_then(Option::take)
            .unwrap_or_else(|| rehydrate(&fault))
    })
}

fn policy<J: Js>(
    js: J,
    name: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    capture_effects(js, |host| crate::composition::dispatch(name, input, host), effect)
}

fn scalar<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::Null | Type::Undefined | Type::Boolean | Type::String => from_host(js, value),
        Type::Number if js.numeric(&value).is_some_and(f64::is_finite) => from_host(js, value),
        _ => Ok(Value::Bool(false)),
    }
}

fn capture_team_options<J: Js>(js: J, effect: &J::Value) -> JsResult<J> {
    let mut thrown = None;
    let result = crate::composition::dispatch("teamOptions", &Value::Null, &mut |kind, payload| {
        let dispatch = || {
            let payload = to_host(js, &payload)?;
            let value = js.invoke(effect, &js.undefined(), &[js.string(kind), payload])?;
            from_host(js, value)
        };
        dispatch().map_err(|error| {
            thrown = Some(error);
            Value::Null
        })
    });
    if let Some(error) = thrown {
        return Err(error);
    }
    let (ok, value) = match result {
        Ok(value) => (true, value),
        Err(fault) => (false, fault),
    };
    js.array(&[js.boolean(ok), to_host(js, &value)?])
}

pub(super) fn to_host<J: Js>(js: J, value: &Value) -> JsResult<J> {
    match value {
        Value::Null => Ok(js.null()),
        Value::Bool(value) => Ok(js.boolean(*value)),
        Value::Number(value) => Ok(js.number(value.as_f64().unwrap_or_default())),
        Value::String(value) if !value.contains('\u{e000}') => Ok(js.string(value)),
        Value::Array(values) => {
            let values = values
                .iter()
                .map(|value| to_host(js, value))
                .collect::<JsResult<J, Vec<_>>>()?;
            js.array(&values)
        }
        Value::String(_) | Value::Object(_) => {
            js.parse(js.string(&crate::js_json_utf16::decode_with(value.to_string(), true)))
        }
    }
}

pub(super) fn from_host<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::Null | Type::Undefined => return Ok(Value::Null),
        Type::Number => {
            if let Some(number) = js
                .numeric(&value)
                .filter(|number| *number >= 0.0 && *number <= f64::from(u32::MAX) && number.fract() == 0.0)
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "Validated integral u32"
                )]
                let number = number as u32;
                return Ok(Value::from(number));
            }
        }
        _ => {}
    }
    let encoded = js.stringify(value)?;
    let encoded = js.text(&encoded).unwrap_or_default();
    serde_json::from_str(&crate::js_json_utf16::encode(&encoded))
        .map_err(|error| js.error("TypeError", &error.to_string()))
}
