use crate::{
    execution::retry::{ProviderRetryDelay, RetryAdmission, RetryBackoff, RetryFacts, provider_retry_delay},
    io::{AbortSignal, Host, Value, bridge::callback_error},
    retry_stream::{Fact, ReasoningPrefix},
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StreamPlan {
    Retry {
        always: bool,
        has_signal: bool,
        #[serde(deserialize_with = "plan_number")]
        cap: f64,
        #[serde(deserialize_with = "plan_number")]
        max_retries: f64,
        #[serde(deserialize_with = "plan_number")]
        initial_delay_ms: f64,
        #[serde(deserialize_with = "plan_number")]
        max_delay_ms: f64,
        #[serde(deserialize_with = "plan_number")]
        jitter_ratio: f64,
        retryable_codes: Vec<String>,
    },
    Failover {
        order: Vec<u32>,
    },
}

// Tagged enums buffer their payload through serde's content model. With
// arbitrary-precision JSON, fractional numbers arrive as number tokens.
fn plan_number<'de, D: serde::Deserializer<'de>>(input: D) -> Result<f64, D::Error> {
    serde_json::Number::deserialize(input)?
        .as_f64()
        .ok_or_else(|| serde::de::Error::custom("invalid number in model stream plan"))
}

struct Effects<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Failure {
    id: u32,
    code: String,
    #[serde(default)]
    aborted: bool,
    provider_retry_after_ms: Option<f64>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Read {
    End,
    Progress { id: u32 },
    Error { id: u32 },
    Chunk { id: u32, prefix: Option<PrefixFacts> },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrefixFacts {
    delta: bool,
    start: bool,
    end: bool,
    ends_reasoning: bool,
    block: u32,
}

enum Attempt {
    Forward(Vec<u32>),
    Failed(Failure),
}

pub async fn run_stream(
    host: &impl Host,
    plan: StreamPlan,
    signal: &AbortSignal,
    emit: impl AsyncFn(Value) -> Result<(), Value>,
) -> Result<(), Value> {
    let effects = Effects { host, signal };
    match plan {
        StreamPlan::Retry {
            always,
            has_signal,
            cap,
            max_retries,
            initial_delay_ms,
            max_delay_ms,
            jitter_ratio,
            retryable_codes,
        } => {
            if always && !has_signal {
                return emit(generated(
                    "error",
                    "INVALID_REQUEST",
                    "an always retry policy requires an AbortSignal or deadline",
                ))
                .await;
            }
            effects
                .retry(
                    RetryConfig {
                        always,
                        cap,
                        max_retries,
                        retryable_codes,
                        backoff: RetryBackoff {
                            initial_delay: initial_delay_ms,
                            max_delay: max_delay_ms,
                            jitter_ratio,
                        },
                    },
                    &emit,
                )
                .await
        }
        StreamPlan::Failover { order } => effects.failover(order, &emit).await,
    }
}

impl<H: Host> Effects<'_, H> {
    async fn call(&self, callback: &str, value: Value) -> Result<Value, Value> {
        self.host
            .call(callback, value, self.signal)
            .await
            .map_err(callback_error)
    }

    async fn read<T: for<'de> Deserialize<'de>>(&self, callback: &str, value: Value) -> Result<T, Value> {
        serde_json::from_value(self.call(callback, value).await?)
            .map_err(|error| json!({ "message": error.to_string() }))
    }

    async fn attempt(
        &self,
        member: Option<u32>,
        cap: f64,
        emit: &impl AsyncFn(Value) -> Result<(), Value>,
    ) -> Result<Attempt, Value> {
        if let Err(error) = self.call("open", json!(member)).await {
            return self.failed(json!({ "cause": error })).await;
        }
        let mut held = Vec::new();
        let mut prefix = ReasoningPrefix::new(cap);
        let inspect_prefix = cap > 0.0 || cap.is_nan();
        loop {
            let (id, facts) = match self.read("read", json!(inspect_prefix)).await {
                Ok(Read::End) if !held.is_empty() => return Ok(Attempt::Forward(held)),
                Ok(Read::End) => return self.failed(json!({ "empty": true })).await,
                Ok(Read::Progress { id }) => {
                    emit(json!({ "kind": "progress", "id": id })).await?;
                    continue;
                }
                Ok(Read::Error { id }) => {
                    self.call("close", Value::Null).await?;
                    return self.failed(json!({ "id": id })).await;
                }
                Ok(Read::Chunk { id, prefix }) => (id, prefix),
                Err(error) => return self.read_failed(error).await,
            };
            held.push(id);
            if !inspect_prefix {
                return Ok(Attempt::Forward(held));
            }
            let Some(facts) = facts else {
                return self
                    .read_failed(json!({ "message": "missing reasoning prefix facts" }))
                    .await;
            };
            match hold(&mut prefix, &facts) {
                Ok(true) => {}
                Ok(false) => return Ok(Attempt::Forward(held)),
                Err(error) => return self.read_failed(error).await,
            }
        }
    }

    async fn read_failed(&self, error: Value) -> Result<Attempt, Value> {
        self.call("close", Value::Null).await?;
        self.failed(json!({ "cause": error })).await
    }

    async fn failed(&self, payload: Value) -> Result<Attempt, Value> {
        self.read("failure", payload).await.map(Attempt::Failed)
    }

    async fn failover(&self, order: Vec<u32>, emit: &impl AsyncFn(Value) -> Result<(), Value>) -> Result<(), Value> {
        let mut first = None;
        let mut members = order.into_iter().peekable();
        while let Some(member) = members.next() {
            let generation = self.call("generation", json!(member)).await?;
            let failure = match self.attempt(Some(member), 0.0, emit).await? {
                Attempt::Forward(ids) => {
                    self.call("succeed", json!({ "member": member, "generation": generation }))
                        .await?;
                    return emit(json!({ "kind": "forward", "ids": ids, "member": member })).await;
                }
                Attempt::Failed(failure) => failure,
            };
            if failure.aborted || failure.code == "ABORTED" {
                return emit(terminal("aborted", Some(failure.id))).await;
            }
            let eligible = self.read("eligible", json!(failure.id)).await?;
            if eligible {
                self.call(
                    "trip",
                    json!({ "member": member, "next": members.peek(), "id": failure.id }),
                )
                .await?;
            } else if first.is_some() {
                continue;
            }
            first = first.or(Some(failure.id));
            if !eligible {
                break;
            }
        }
        emit(terminal("error", first)).await
    }

    async fn retry(&self, config: RetryConfig, emit: &impl AsyncFn(Value) -> Result<(), Value>) -> Result<(), Value> {
        let mut retries = 0.0;
        loop {
            let failure = match self.attempt(None, config.cap, emit).await? {
                Attempt::Forward(ids) => return emit(json!({ "kind": "forward", "ids": ids })).await,
                Attempt::Failed(failure) => failure,
            };
            match config.admission(&failure, retries) {
                RetryAdmission::Aborted => return emit(terminal("aborted", Some(failure.id))).await,
                RetryAdmission::GiveUp => return emit(terminal("error", Some(failure.id))).await,
                RetryAdmission::Retry => {}
            }
            retries += 1.0;
            let Some(delay) = self.retry_delay(&config, &failure, retries).await? else {
                return emit(terminal("error", Some(failure.id))).await;
            };
            self.call(
                "retry",
                json!({ "attempt": retries, "id": failure.id, "delayMs": delay }),
            )
            .await?;
            if self.host.sleep(timer_delay(delay), self.signal).await.is_err() {
                return emit(generated(
                    "aborted",
                    "ABORTED",
                    "model call aborted while waiting to retry",
                ))
                .await;
            }
        }
    }

    async fn retry_delay(&self, config: &RetryConfig, failure: &Failure, retry: f64) -> Result<Option<f64>, Value> {
        match provider_retry_delay(
            config.always,
            failure.provider_retry_after_ms.unwrap_or(0.0),
            config.backoff.max_delay,
        ) {
            ProviderRetryDelay::GiveUp => Ok(None),
            ProviderRetryDelay::Requested(delay) => Ok(Some(delay)),
            ProviderRetryDelay::Local => {
                let sample: Option<f64> = self.read("random", Value::Null).await?;
                config
                    .backoff
                    .delay(retry, sample.unwrap_or(f64::NAN))
                    .map(Some)
                    .map_err(|error| json!({ "message": error.to_string() }))
            }
        }
    }
}

fn hold(prefix: &mut ReasoningPrefix, facts: &PrefixFacts) -> Result<bool, Value> {
    prefix.hold(|fact| {
        Ok(match fact {
            Fact::ReasoningDelta => u32::from(facts.delta),
            Fact::ReasoningStart => u32::from(facts.start),
            Fact::BlockEnd => u32::from(facts.end),
            Fact::EndsReasoning => u32::from(facts.ends_reasoning),
            Fact::BlockId => facts.block,
        })
    })
}

struct RetryConfig {
    always: bool,
    cap: f64,
    max_retries: f64,
    retryable_codes: Vec<String>,
    backoff: RetryBackoff,
}

impl RetryConfig {
    fn admission(&self, failure: &Failure, retries: f64) -> RetryAdmission {
        RetryFacts {
            aborted: failure.aborted || failure.code == "ABORTED",
            always: self.always,
            allowed_code: self.retryable_codes.contains(&failure.code),
            retries,
            max_retries: self.max_retries,
        }
        .admission()
    }
}

fn terminal(reason: &str, id: Option<u32>) -> Value {
    json!({ "kind": "terminal", "reason": reason, "id": id })
}

fn generated(reason: &str, code: &str, message: &str) -> Value {
    json!({ "kind": "terminal", "reason": reason, "failure": { "code": code, "message": message } })
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "web timer delays are truncated after bounding to the signed 32 bit range"
)]
/// Clamp and truncate the timer for a provider retry.
pub(crate) fn timer_delay(delay: f64) -> u64 {
    delay.clamp(1.0, 2_147_483_647.0) as u64
}
