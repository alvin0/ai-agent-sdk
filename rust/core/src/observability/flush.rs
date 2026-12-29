use crate::{
    delivery::delivery_failure_action,
    io::{AbortSignal, Host, HostError},
};
use serde_json::{Value, json};

/// Deliver the entries in one foreground or background flush. Host callbacks
/// retain event identities, exporter receivers, and the caller's abort reason.
pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let background = input.get("background") == Some(&Value::Bool(true));
    let count = input.get("registrations").and_then(Value::as_u64).unwrap_or_default();
    let mut flush = Flush {
        host,
        signal,
        background,
        failures: Vec::new(),
        skipped: Vec::new(),
        progressed: false,
        yielded: false,
        timed_out: false,
    };
    let result = flush.deliver(count).await;
    let timeout = flush
        .effect(
            "endFlush",
            json!({ "failures": flush.failures, "background": background }),
        )
        .await?;
    result?;
    Ok(summary(
        !flush.failures.is_empty(),
        flush.timed_out || timeout == Value::Bool(true),
        json!(flush.skipped),
        flush.progressed,
    ))
}

pub(super) fn summary(failed: bool, timed_out: bool, skipped: Value, progressed: bool) -> Value {
    json!({
        "failed": failed, "timedOut": timed_out,
        "paced": failed, "skipped": skipped, "progressed": progressed,
    })
}

pub(super) fn accepted(batch: &Value, reply: &Value) -> bool {
    reply.get("batchId") == Some(batch) && reply.get("accepted") == Some(&Value::Bool(true))
}

struct Flush<'a, H> {
    host: &'a H,
    signal: &'a AbortSignal,
    background: bool,
    failures: Vec<String>,
    skipped: Vec<String>,
    progressed: bool,
    yielded: bool,
    timed_out: bool,
}

impl<H: Host> Flush<'_, H> {
    async fn effect(&self, kind: &str, input: Value) -> Result<Value, HostError> {
        self.host.call(kind, input, self.signal).await
    }

    async fn deliver(&mut self, count: u64) -> Result<(), HostError> {
        if count == 0 {
            self.effect("removeWithoutExporters", Value::Null).await?;
        }
        for position in 0..count {
            let id = self.effect("selectExporter", json!(position)).await?;
            let id = id.as_str().unwrap_or_default();
            if self.background && self.effect("paused", Value::Null).await? == Value::Bool(true) {
                self.skipped.push(id.to_owned());
                self.shed().await?;
            } else {
                self.exporter(id).await?;
            }
            if self.yielded {
                break;
            }
        }
        Ok(())
    }

    async fn shed(&self) -> Result<(), HostError> {
        if self.effect("bestEffort", Value::Null).await? == Value::Bool(true)
            && self.effect("down", Value::Null).await? == Value::Bool(true)
            && self.effect("pressure", Value::Null).await? == Value::Bool(true)
        {
            self.effect("shed", Value::Null).await?;
        }
        Ok(())
    }

    async fn exporter(&mut self, id: &str) -> Result<(), HostError> {
        while self.effect("selectBatch", Value::Null).await? == Value::Bool(true) {
            if self.effect("yield", Value::Null).await? == Value::Bool(true) {
                self.yielded = true;
                break;
            }
            let abort = self.effect("abortState", Value::Null).await?;
            if !abort.is_null() {
                self.timed_out |= abort == "timeout";
                break;
            }
            if self.export(id).await? {
                self.progressed = true;
                self.effect("acknowledge", Value::Null).await?;
            } else {
                break;
            }
        }
        Ok(())
    }

    async fn export(&mut self, id: &str) -> Result<bool, HostError> {
        let batch = self.effect("createBatch", Value::Null).await?;
        let (error, invalid) = match self.effect("export", Value::Null).await {
            Ok(reply) if accepted(&batch, &reply) => {
                return Ok(true);
            }
            Ok(_) => (Value::Null, true),
            Err(error) => (crate::io::bridge::callback_error(error), false),
        };
        self.timed_out |= self.effect("abortState", Value::Null).await? == "timeout";
        if !self.failures.iter().any(|existing| existing == id) {
            self.failures.push(id.to_owned());
        }
        let tentative = self.background && self.effect("tentative", Value::Null).await? == Value::Bool(true);
        let best_effort = self.effect("bestEffort", Value::Null).await? == Value::Bool(true);
        let action = delivery_failure_action(best_effort, self.background, tentative);
        if action.record {
            self.effect(
                "recordFailure",
                json!({ "error": error, "invalid": invalid, "exporter": id }),
            )
            .await?;
        }
        if action.settle || (action.when_pressured && self.effect("pressure", Value::Null).await? == Value::Bool(true))
        {
            self.effect("settleFailed", Value::Null).await?;
        }
        Ok(false)
    }
}
