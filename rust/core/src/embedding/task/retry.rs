use super::{AbortSignal, Host, Value, call, decode, fault, planner::Number};
use crate::{
    execution::retry::{ProviderRetryDelay, RetryAdmission, RetryBackoff, RetryFacts, provider_retry_delay},
    io::HostError,
};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryInput {
    policy: Policy,
    custom_sleep: bool,
    separate_request_signal: bool,
    succeeded: bool,
    #[serde(default)]
    batch_index: Option<Number>,
    #[serde(default)]
    shaped_errors: bool,
    #[serde(default)]
    resume_failure: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    mode: String,
    initial_delay_ms: f64,
    max_delay_ms: f64,
    jitter_ratio: f64,
    #[serde(default)]
    max_retries: f64,
    #[serde(default)]
    retryable_codes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Failure {
    failure_code: String,
    retry_after: Option<Number>,
    dispatch: String,
}

pub async fn run_retry(host: &impl Host, input: RetryInput, signal: &AbortSignal) -> Result<Value, Value> {
    if input.succeeded {
        return Err(json!({
            "embeddingFault": "alreadySucceeded", "code": crate::embedding::errors::CONFIGURATION_INVALID,
            "message": format!("embedding batch {} already succeeded and must not be dispatched again",
                input.batch_index.map_or(f64::NAN, f64::from)),
        }));
    }
    let shaped_errors = input.shaped_errors;
    let mut result = RetryDriver {
        host,
        input,
        signal,
        effects: AbortSignal::default(),
    }
    .run()
    .await?;
    if shaped_errors {
        super::retry_error::shape(&mut result);
    }
    Ok(result)
}

struct RetryDriver<'a, H> {
    host: &'a H,
    input: RetryInput,
    signal: &'a AbortSignal,
    effects: AbortSignal,
}

impl<H: Host> RetryDriver<'_, H> {
    async fn run(&self) -> Result<Value, Value> {
        let mut records = Vec::new();
        let mut attempt = 1_u32;
        loop {
            // A composed call may have already sent attempt one. Import its
            // rejection even when cancellation arrived during that attempt.
            // Admission for all future dispatches still checks cancellation.
            let effect = if self.input.resume_failure && attempt == 1 {
                "resumeFailure"
            } else if self.cancelled().await? {
                return Ok(before_dispatch(records));
            } else {
                "attempt"
            };
            let error = match self.host.call(effect, json!(attempt), &self.effects).await {
                Ok(_) if effect == "resumeFailure" => return Err(fault("missing embedding failure")),
                Ok(response) if response.is_null() => return Ok(before_dispatch(records)),
                Ok(response) => {
                    records.push(json!({ "attempt": attempt, "outcome": "success", "dispatch": response }));
                    return Ok(json!({ "phase": "succeeded", "records": records }));
                }
                Err(HostError::Callback(error)) => error,
                Err(error) => return Err(fault(error.to_string())),
            };
            let failure: Failure = decode(error.clone())?;
            records.push(json!({
                "attempt": attempt, "outcome": "failure", "dispatch": failure.dispatch,
                "failureCode": failure.failure_code,
            }));
            let (delay, retryable) = self.plan(&failure, attempt).await?;
            let mut terminal = TerminalFailure {
                reason: "attempt",
                error,
                dispatch: &failure.dispatch,
                retryable,
            };
            let Some(delay) = delay else {
                return Ok(terminal.finish(records));
            };
            self.notify(&failure, attempt, delay).await?;
            if !self.sleep(delay).await? {
                terminal.retryable = false;
                terminal.reason = "duringSleep";
                return Ok(terminal.finish(records));
            }
            attempt = attempt
                .checked_add(1)
                .ok_or_else(|| fault("embedding retry counter exhausted"))?;
        }
    }

    async fn plan(&self, failure: &Failure, attempt: u32) -> Result<(Option<f64>, bool), Value> {
        let policy = &self.input.policy;
        let always = policy.mode == "always";
        let allowed_code = policy.retryable_codes.contains(&failure.failure_code);
        let admission = RetryFacts {
            aborted: self.cancelled().await?
                || matches!(
                    failure.failure_code.as_str(),
                    "ABORTED" | crate::embedding::errors::ABORTED
                ),
            always,
            allowed_code,
            retries: f64::from(attempt - 1),
            max_retries: policy.max_retries,
        }
        .admission();
        match admission {
            RetryAdmission::Aborted => Ok((None, false)),
            RetryAdmission::GiveUp => Ok((None, allowed_code)),
            RetryAdmission::Retry => Ok((
                self.retry_delay(failure, always, attempt).await?,
                always || allowed_code,
            )),
        }
    }

    async fn cancelled(&self) -> Result<bool, Value> {
        if self.signal.is_aborted() {
            return Ok(true);
        }
        if self.input.separate_request_signal {
            return decode(call(self.host, "requestAborted", Value::Null, &self.effects).await?);
        }
        Ok(false)
    }

    async fn retry_delay(&self, failure: &Failure, always: bool, retry: u32) -> Result<Option<f64>, Value> {
        let policy = &self.input.policy;
        match provider_retry_delay(
            always,
            failure.retry_after.map_or(f64::NAN, f64::from),
            policy.max_delay_ms,
        ) {
            ProviderRetryDelay::GiveUp => Ok(None),
            ProviderRetryDelay::Requested(delay) => Ok(Some(delay)),
            ProviderRetryDelay::Local => {
                let random: Number = decode(call(self.host, "random", Value::Null, &self.effects).await?)?;
                RetryBackoff {
                    initial_delay: policy.initial_delay_ms,
                    max_delay: policy.max_delay_ms,
                    jitter_ratio: policy.jitter_ratio,
                }
                .delay(f64::from(retry), random.into())
                .map(Some)
                .map_err(|error| fault(error.to_string()))
            }
        }
    }

    async fn notify(&self, failure: &Failure, attempt: u32, delay: f64) -> Result<(), Value> {
        call(
            self.host,
            "retry",
            json!({
                "attempt": attempt,
                "delayMs": Number::from(delay),
                "failureCode": failure.failure_code,
                "dispatch": failure.dispatch,
            }),
            &self.effects,
        )
        .await
        .map(|_| ())
    }

    async fn sleep(&self, delay: f64) -> Result<bool, Value> {
        if self.input.custom_sleep {
            return decode(call(self.host, "sleep", json!(Number::from(delay)), &self.effects).await?);
        }
        if self.signal.is_aborted() {
            return Ok(false);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "timer delays use whole milliseconds with a minimum of one"
        )]
        let millis = delay.max(1.0) as u64;
        match self.host.sleep(millis, self.signal).await {
            Ok(()) => Ok(true),
            Err(HostError::Aborted(_)) => Ok(false),
            Err(error) => Err(fault(error.to_string())),
        }
    }
}

fn before_dispatch(records: Vec<Value>) -> Value {
    TerminalFailure {
        reason: "beforeDispatch",
        error: Value::Null,
        dispatch: if records.is_empty() { "not-sent" } else { "unknown" },
        retryable: false,
    }
    .finish(records)
}

struct TerminalFailure<'a> {
    reason: &'a str,
    error: Value,
    dispatch: &'a str,
    retryable: bool,
}

impl TerminalFailure<'_> {
    fn finish(self, records: Vec<Value>) -> Value {
        json!({
            "phase": "failed", "records": records, "reason": self.reason, "error": self.error,
            "dispatch": self.dispatch, "retryable": self.retryable,
        })
    }
}
