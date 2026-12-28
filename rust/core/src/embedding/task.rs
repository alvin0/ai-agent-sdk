//! Logical embedding call driven by host-owned inputs and adapter callbacks.

mod assembly;
mod cache_partition;
mod limiter_task;
mod planner;
mod retry;
mod retry_error;
mod settlement;

pub use retry::{RetryInput, run_retry};

use super::{EmbeddingBatchPlanner, usable_limit};
use crate::io::{
    AbortSignal, Host, HostError, Value,
    bridge::{BridgeTask, SyncEffects},
};
use assembly::{Assembly, BatchResult};
use cache_partition::Prepared;
use futures_util::{
    StreamExt,
    future::{Either, select},
    stream::FuturesUnordered,
};
use planner::{BatchPlan, Plans};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingCall {
    pub input_count: u32,
    pub pending_count: u32,
    pub concurrency: u32,
    pub max_items: Option<f64>,
    pub max_tokens: Option<f64>,
    pub max_bytes: Option<f64>,
    pub cached_indexes: Vec<u32>,
}

#[derive(Deserialize)]
struct TaskInput {
    operation: Operation,
    #[serde(default)]
    lease: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Operation {
    Embed,
    Retry,
    Limit,
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let TaskInput { operation, lease } = crate::js_json_utf16::from_host(input)?;
    match operation {
        Operation::Embed => {
            let mut task = BridgeTask::new(sync, |host, signal| async move { run_prepared(&host, &signal).await });
            task.lease_callbacks = lease;
            Ok(task)
        }
        Operation::Limit => {
            let input = crate::js_json_utf16::from_host(input)?;
            Ok(BridgeTask::new(sync, move |host, _| async move {
                limiter_task::run(&host, input).await
            }))
        }
        Operation::Retry => {
            let input = crate::js_json_utf16::from_host(input)?;
            Ok(BridgeTask::new(sync, move |host, signal| async move {
                run_retry(&host, input, &signal).await
            }))
        }
    }
}

pub async fn run_prepared(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    let prepared = cache_partition::prepare(host).await?;
    execute(host, prepared, signal).await
}

pub async fn run(host: &impl Host, input: EmbeddingCall, signal: &AbortSignal) -> Result<Value, Value> {
    execute(
        host,
        Prepared {
            config: input,
            cache: false,
            cache_summary: false,
            vector_runs: false,
            configure: false,
            default_estimator: false,
            default_measurement_bytes: false,
        },
        signal,
    )
    .await
}

async fn execute(host: &impl Host, prepared: Prepared, signal: &AbortSignal) -> Result<Value, Value> {
    let Prepared {
        config: input,
        vector_runs,
        cache,
        default_estimator,
        default_measurement_bytes,
        ..
    } = prepared;
    if input.concurrency == 0 || input.pending_count > input.input_count {
        return Err(fault("invalid embedding task configuration"));
    }
    let bound = |value: Option<f64>, default| value.filter(|value| usable_limit(*value)).unwrap_or(default);
    let planner = EmbeddingBatchPlanner::new(
        bound(input.max_items, 96.0),
        bound(input.max_tokens, 100_000.0),
        bound(input.max_bytes, 1_048_576.0),
    )
    .map_err(|error| fault(error.to_string()))?;
    let plans = Plans::new(
        planner,
        input.pending_count,
        default_estimator,
        default_measurement_bytes,
    );
    let assembly = Assembly::new(input.input_count, input.cached_indexes, vector_runs)?;
    schedule(
        host,
        plans,
        assembly,
        Schedule {
            signal,
            concurrency: input.concurrency,
            cache,
        },
    )
    .await
}

struct Schedule<'a> {
    signal: &'a AbortSignal,
    concurrency: u32,
    cache: bool,
}

async fn schedule(
    host: &impl Host,
    mut plans: Plans,
    mut assembly: Assembly,
    config: Schedule<'_>,
) -> Result<Value, Value> {
    let Schedule {
        signal,
        concurrency,
        cache,
    } = config;
    let effects = AbortSignal::default();
    let mut running = FuturesUnordered::new();
    let mut first_error = None;
    let mut exhausted = false;

    while !exhausted && first_error.is_none() && !signal.is_aborted() {
        if running.len() >= concurrency as usize {
            if let Some(result) = running.next().await {
                collect(result, &mut assembly, &mut first_error);
            }
            continue;
        }

        let pull = plans.next(host, &effects, (signal, !running.is_empty()));
        let next = pull_while_running(pull, &mut running, &mut assembly, &mut first_error).await;
        match next {
            Ok(Some(plan)) if first_error.is_none() && !signal.is_aborted() => {
                running.push(dispatch(host, plan, &effects, cache));
            }
            Ok(Some(_)) => {}
            Ok(None) => exhausted = !signal.is_aborted(),
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }

    // Each admitted JS adapter gets the caller's signal and owns its teardown.
    // Keep polling its settlement and retain the first failure.
    while let Some(result) = running.next().await {
        collect(result, &mut assembly, &mut first_error);
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    if !exhausted {
        return Err(json!({
            "embeddingFault": "aborted", "code": crate::embedding::errors::ABORTED,
            "message": "embedding call aborted before every batch was dispatched",
        }));
    }
    assembly.finish(host, &effects).await
}

type Settlement = Result<(u32, BatchResult), Value>;

async fn pull_while_running(
    pull: impl Future<Output = Result<Option<BatchPlan>, Value>>,
    running: &mut FuturesUnordered<impl Future<Output = Settlement>>,
    assembly: &mut Assembly,
    first_error: &mut Option<Value>,
) -> Result<Option<BatchPlan>, Value> {
    let mut pull = std::pin::pin!(pull);
    while !running.is_empty() {
        match select(running.next(), pull).await {
            Either::Left((result, pending)) => {
                if let Some(result) = result {
                    collect(result, assembly, first_error);
                }
                pull = pending;
            }
            Either::Right((plan, _)) => return plan,
        }
    }
    pull.await
}

fn collect(result: Result<(u32, BatchResult), Value>, assembly: &mut Assembly, first_error: &mut Option<Value>) {
    if let Err(error) = result.and_then(|(ordinal, result)| assembly.accept(ordinal, result)) {
        first_error.get_or_insert(error);
    }
}

async fn dispatch(
    host: &impl Host,
    plan: BatchPlan,
    effects: &AbortSignal,
    cache: bool,
) -> Result<(u32, BatchResult), Value> {
    use crate::run_engine::host_executor::{HostAction, HostOperation};
    use settlement::{Batch, Effect, Receipt};

    let ordinal = plan.batch_index;
    let count: fn(&BatchResult) -> usize = |result| result.vectors.len();
    let mut batch = Batch::new(plan, ordinal, cache.then_some(count), || {
        fault("invalid embedding batch receipt")
    });
    let mut receipt = Receipt::Start;
    loop {
        receipt = match batch.resume(receipt) {
            HostAction::Effect(Effect::Dispatch(plan)) => call(host, "embedBatch", json!(plan), effects)
                .await
                .and_then(decode)
                .map_or_else(Receipt::Failed, Receipt::Settled),
            HostAction::Effect(Effect::Write { batch, position }) => {
                call(host, "cacheWrite", json!([batch, position]), effects)
                    .await
                    .map_or_else(Receipt::Failed, |_| Receipt::Acknowledged)
            }
            HostAction::Effect(Effect::End { batch }) => call(host, "completeBatch", json!(batch), effects)
                .await
                .map_or_else(Receipt::Failed, |_| Receipt::Acknowledged),
            HostAction::Finish(result) => return Ok(result),
            HostAction::Throw(error) => return Err(error),
        };
    }
}

async fn call(host: &impl Host, name: &str, payload: Value, signal: &AbortSignal) -> Result<Value, Value> {
    host.call(name, payload, signal).await.map_err(effect_fault)
}

fn effect_fault(error: HostError) -> Value {
    match error {
        HostError::Callback(cause) | HostError::Aborted(cause) => cause,
        error => fault(error.to_string()),
    }
}

fn decode<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, Value> {
    serde_json::from_value(value).map_err(|error| fault(error.to_string()))
}

fn fault(message: impl Into<String>) -> Value {
    json!({ "embeddingFault": "bridge", "message": message.into() })
}
