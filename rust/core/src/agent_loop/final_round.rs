use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use serde_json::json;

struct Terminal<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
}

impl<H: Host> Terminal<'_, H> {
    async fn call(&self, name: &str, value: Value) -> Result<Value, Value> {
        self.host.call(name, value, self.signal).await.map_err(callback_error)
    }

    async fn step(&self, name: &str) -> Result<(), Value> {
        self.call(name, Value::Null).await.map(|_| ())
    }

    async fn fact(&self, name: &str) -> Result<bool, Value> {
        Ok(self.call(name, Value::Null).await? == true)
    }

    async fn admitted(&self) -> Result<bool, Value> {
        Ok(self.fact("retryBudget").await? && self.fact("admit").await?)
    }

    async fn retry(&self) -> Result<(), Value> {
        while self.fact("error").await?
            && !self.fact("usageRequired").await?
            && !self.fact("aborted").await?
            && !self.fact("usageUnavailable").await?
            && self.admitted().await?
        {
            if !self.fact("retryHook").await? || !self.fact("admit").await? {
                break;
            }
            self.step("grantRetry").await?;
            self.step("request").await?;
        }
        Ok(())
    }

    async fn allow_empty_retry(&self) -> Result<bool, Value> {
        Ok(!self.fact("usageRequired").await?
            && !self.fact("usageUnavailable").await?
            && self.fact("unanswered").await?
            && !self.fact("aborted").await?
            && self.admitted().await?)
    }
}

const STRUCTURED: &str = concat!(
    "The process phase is complete. Return the final answer now in the requested output format. ",
    "Do not call tools.",
);
const EMPTY: &str = concat!(
    "Your last reply contained no answer. Tools are disabled now. Write the answer for the user now, in text, ",
    "from the evidence already gathered, and state what could not be checked.",
);

pub async fn run(host: &impl Host, signal: &AbortSignal, operation: &str) -> Result<Value, Value> {
    let round = Terminal { host, signal };
    if operation == "retry-final" {
        round.retry().await?;
        return Ok(Value::Null);
    }
    let forced = operation == "force-final";
    if !forced {
        round
            .call(
                "prompt",
                json!({"text": STRUCTURED, "producer": "structured-output-finalizer"}),
            )
            .await?;
    }
    round.step("request").await?;
    round.retry().await?;
    if forced && round.allow_empty_retry().await? {
        round.step("retain").await?;
        round
            .call("prompt", json!({"text": EMPTY, "producer": "forced-answer-empty"}))
            .await?;
        round.step("consumeRetry").await?;
        round.step("request").await?;
    }
    round.call("commit", json!(forced)).await
}
