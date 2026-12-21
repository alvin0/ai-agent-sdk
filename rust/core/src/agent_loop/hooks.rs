use crate::{
    io::{AbortSignal, Host, bridge::callback_error},
    provider_http::race,
};
use serde_json::{Value, json};
use std::future::pending;

fn milliseconds(raw: &Value, name: &str, rule: &str) -> Result<u64, crate::io::bridge::policy::Fault> {
    let value = raw.as_f64().unwrap_or(f64::NAN);
    super::config::check(value, name, rule)?;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a positive safe integer"
    )]
    let duration = value as u64;
    Ok(duration)
}

pub fn timeout(raw: &Value) -> Result<Option<u64>, crate::io::bridge::policy::Fault> {
    if raw.is_null() || raw == "auto" {
        return Ok(None);
    }
    milliseconds(raw, "hookTimeoutMs", "hook").map(Some)
}

struct Hook<'a, H> {
    host: &'a H,
    caller: &'a AbortSignal,
    effects: AbortSignal,
    name: &'a str,
}

impl<H: Host> Hook<'_, H> {
    async fn effect(&self, name: &str, payload: Value) -> Result<Value, Value> {
        self.host
            .call(name, payload, &self.effects)
            .await
            .map_err(callback_error)
    }

    async fn end(&self, status: &str, error: Option<&Value>) -> Result<(), Value> {
        self.effect("end", json!({ "status": status, "error": error })).await?;
        Ok(())
    }

    async fn sleep(&self, ms: u64) -> Result<(), Value> {
        self.host.sleep(ms, &self.effects).await.map_err(callback_error)
    }

    async fn cancelled(&self, deadline: bool, timeout: Option<u64>, teardown: u64) -> Result<Value, Value> {
        let cause = self.effect("cancel", json!(deadline)).await?;
        let wait = if teardown > 2_147_483_647 { 1 } else { teardown };
        let (code, message) = match race(self.effect("settle", Value::Null), self.sleep(wait)).await {
            Ok(result) => {
                result?;
                if !deadline || self.caller.is_aborted() {
                    self.end("aborted", Some(&cause)).await?;
                    return self.effect("reject", cause).await;
                }
                (
                    "HOOK_TIMEOUT",
                    format!("turn hook '{}' exceeded {}ms", self.name, timeout.unwrap_or_default()),
                )
            }
            Err(result) => {
                result?;
                (
                    "HOOK_TEARDOWN_TIMEOUT",
                    format!(
                        "turn hook '{}' ignored cancellation for more than {teardown}ms",
                        self.name
                    ),
                )
            }
        };
        let failure = json!({ "code": code, "message": message, "cause": cause });
        self.end("error", Some(&failure)).await?;
        self.effect("reject", failure).await
    }

    async fn await_hook(&self, timeout: Option<u64>, teardown: u64) -> Result<Value, Value> {
        let deadline = async {
            if let Some(ms) = timeout {
                self.sleep(ms).await
            } else {
                pending().await
            }
        };
        match race(race(self.caller.aborted(), deadline), self.effect("await", Value::Null)).await {
            Ok(Ok(_)) => self.cancelled(false, timeout, teardown).await,
            Ok(Err(result)) => {
                result?;
                self.cancelled(true, timeout, teardown).await
            }
            Err(result) => {
                let result = match result {
                    Ok(value) => self.end("success", None).await.map(|()| value),
                    Err(error) => Err(error),
                };
                if let Err(error) = &result {
                    self.end("error", Some(error)).await?;
                }
                result
            }
        }
    }
}

/// Run a host callback with a deadline and a bounded cancellation settlement period.
pub async fn run(host: &impl Host, input: &Value, caller: &AbortSignal) -> Result<Value, Value> {
    let hook = Hook {
        host,
        caller,
        effects: AbortSignal::default(),
        name: input.get("name").and_then(Value::as_str).unwrap_or_default(),
    };
    let limits = hook.effect("start", Value::Null).await?;
    let timeout = timeout(limits.get("timeout").unwrap_or(&Value::Null)).map_err(fault)?;
    let teardown = milliseconds(
        limits.get("teardown").unwrap_or(&json!(30_000)),
        "hookTeardownTimeoutMs",
        "integer",
    )
    .map_err(fault)?;
    hook.await_hook(timeout, teardown).await
}

fn fault(fault: crate::io::bridge::policy::Fault) -> Value {
    json!({ "name": fault.name, "message": fault.message })
}
