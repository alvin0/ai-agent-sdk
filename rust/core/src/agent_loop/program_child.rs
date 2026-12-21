use super::program_constants as codes;
use super::{
    program,
    slot::{self, Slot, Stage},
};
use crate::{
    io::{AbortSignal, Host},
    tool::result,
};
use serde_json::{Value, json};

async fn failure(slot: &Slot<'_, impl Host>, code: &str, message: &str) -> Result<Value, Value> {
    slot.effect("result", result::failure(&json!(message), &json!(code)))
        .await
}

async fn aborted(slot: &Slot<'_, impl Host>, message: &str) -> Result<Value, Value> {
    failure(slot, "TOOL_ABORTED", message).await
}

async fn execute(slot: &Slot<'_, impl Host>) -> Result<Value, Value> {
    match slot.stage("authorization").await? {
        Stage::Cancelled => return aborted(slot, "the call was cancelled").await,
        Stage::Ready(value) if value == false => return Ok(Value::Null),
        Stage::Ready(_) => {}
    }
    if let Err(error) = slot.stage("checkpoint").await {
        return slot.effect("checkpointFailure", error).await;
    }

    launch(slot).await
}

async fn launch(slot: &Slot<'_, impl Host>) -> Result<Value, Value> {
    if !slot.yes("current").await? {
        return slot.run("staleResult").await;
    }
    if slot.yes("fatal").await? || slot.yes("aborted").await? {
        return aborted(slot, "the program was cancelled").await;
    }
    slot.run("confirm").await?;
    if matches!(slot.stage("execution").await?, Stage::Cancelled) {
        aborted(slot, "the call was cancelled").await?;
    }
    if matches!(slot.stage("finalization").await?, Stage::Cancelled) {
        aborted(slot, "the call was cancelled").await?;
    }
    Ok(Value::Null)
}

async fn bounded(slot: &Slot<'_, impl Host>) -> Result<Value, Value> {
    slot.run("prepare").await?;
    if !slot.yes("reserve").await? {
        slot.run("latchBudget").await?;
        failure(slot, codes::BUDGET_EXHAUSTED, "the turn has spent its tool-call budget").await?;
    } else {
        let result = execute(slot).await;
        slot.run("release").await?;
        result?;
    }
    slot.run("snapshot").await
}

async fn publish(slot: &Slot<'_, impl Host>, input: &Value) -> Result<Value, Value> {
    let publishable = slot.yes("current").await? && !slot.yes("aborted").await?;
    if !slot.yes("current").await? {
        slot.run("latchStale").await?;
    }
    let result_error = slot.yes("isError").await?;
    let status = status(slot.yes("aborted").await?, result_error);
    slot.effect("spanEnd", json!(status)).await?;
    if !publishable {
        return slot.run("refusal").await;
    }
    if slot.yes("concludes").await? {
        slot.run("conclude").await?;
    }
    if result_error {
        return slot.run("resultRefusal").await;
    }
    structured(slot, input).await
}

fn status(aborted: bool, failed: bool) -> &'static str {
    match (aborted, failed) {
        (true, _) => "aborted",
        (false, true) => "error",
        (false, false) => "success",
    }
}

async fn structured(slot: &Slot<'_, impl Host>, input: &Value) -> Result<Value, Value> {
    let tool = input.get("tool").and_then(Value::as_str).unwrap_or_default();
    if !slot.yes("hasValue").await? {
        return Ok(program::refusal(
            codes::STRUCTURED_OUTPUT_UNAVAILABLE,
            &format!("\"{tool}\" returned no structured value the program may read"),
        ));
    }
    match slot.run("schema").await?.as_str() {
        Some("invalid") => Ok(program::refusal(
            codes::OUTPUT_SCHEMA_MISMATCH,
            &format!("\"{tool}\" returned a value outside its declared output schema"),
        )),
        verdict => {
            let schema = if verdict == Some("valid") {
                "validated"
            } else {
                "unchecked"
            };
            slot.effect("success", json!({ "schema": schema, "retain": input.get("retain") }))
                .await
        }
    }
}

pub async fn run(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, Value> {
    let slot = slot::context(host, input, signal);
    slot.run("spanStart").await?;
    if let Err(error) = bounded(&slot).await {
        slot.effect("executionFailure", error).await?;
    }
    publish(&slot, input).await
}
