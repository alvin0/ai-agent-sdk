use super::call;
use crate::io::{
    AbortSignal, Host,
    bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let flag = |key| input.get(key) == Some(&Value::Bool(true));
    let effect = match operation {
        "sessionInputMessage" => match input.as_str() {
            Some("string") => "text",
            Some("user") => "freeze",
            _ => return Err(Fault::new("TypeError", "agent input message must have role user")),
        },
        "sessionInject" => {
            if flag("running") && host("inFlight", Value::Null)? == Value::Bool(true) {
                return host("queue", Value::Null);
            }
            host("drain", Value::Null)?;
            "append"
        }
        "sessionAppendInput" => return append_input(input, host),
        "sessionSealRun" => return seal_run(host),
        "sessionBeginLifecycle" => return session_binding(host),
        "sessionInputBoundary" => return input_boundary(input, host),
        "sessionRuntimeBinding" if !flag("available") => {
            return Err(Fault::new("TypeError", "Runtime session is unavailable"));
        }
        "sessionRuntimeBinding" => "binding",
        "sessionInstruction" => return system_instruction(host),
        "sessionCompactionConfig" => match input.as_str() {
            Some("disabled") => return Ok(Value::Null),
            Some("default") => "definition",
            _ => "resolve",
        },
        "sessionTraceAccount" => {
            return match trace_account(input.as_str()) {
                TraceAccount::Start(kind) => host("start", json!(kind)),
                TraceAccount::End => host("end", Value::Null),
                TraceAccount::Ignore => Ok(Value::Null),
            };
        }
        _ => return Err(Fault::new("TypeError", "Unknown session effect operation")),
    };
    host(effect, Value::Null)
}

pub(crate) enum TraceAccount {
    Start(&'static str),
    End,
    Ignore,
}

pub(crate) fn trace_account(kind: Option<&str>) -> TraceAccount {
    match kind {
        Some("execute_tool") => TraceAccount::Start("tool"),
        Some("compact") => TraceAccount::Start("compaction"),
        Some("span-end") => TraceAccount::End,
        _ => TraceAccount::Ignore,
    }
}

fn append_input(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.get("hasInput") != Some(&Value::Bool(true)) {
        return Ok(Value::Null);
    }
    host("message", Value::Null)?;
    if host("capture", Value::Null)? == Value::Bool(true) {
        host("objective", Value::Null)?;
    }
    let step = if input.get("rewritten") == Some(&Value::Bool(true)) {
        "inspected"
    } else {
        "append"
    };
    host(step, Value::Null)
}

fn seal_run(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("seal", Value::Null)? != Value::Bool(true) {
        return Ok(Value::Null);
    }
    host("abort", Value::Null)?;
    host("tools", Value::Null)?;
    host(
        "finalize",
        json!({
            "status": "aborted",
            "code": "RUNTIME_OPERATION_ABORTED",
            "message": "Runtime close sealed an unsettled agent run"
        }),
    )
}

fn session_binding(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("hasInput", Value::Null)? == Value::Bool(true) && host("worker", Value::Null)? == Value::Bool(true) {
        host("task", Value::Null)?;
    }
    if host("runtime", Value::Null)? == Value::Bool(true) {
        host("initial", Value::Null)?;
    }
    host("begin", Value::Null)
}

fn input_boundary(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let kind = input.get("type").and_then(Value::as_str).unwrap_or_default();
    if kind == "agent-end" {
        host("outcome", Value::Null)?;
    }
    if kind == "span-start" && input.get("kind").and_then(Value::as_str) == Some("chat") {
        return host("chat", Value::Null);
    }
    if host("inFlight", Value::Null)? != Value::Bool(true) {
        return Ok(Value::Null);
    }
    if kind == "tool-call" || (kind == "assistant-message" && host("toolMessage", Value::Null)? == Value::Bool(true)) {
        host("tool", Value::Null)?;
    }
    let boundary = match kind {
        "step-end" => "stepEnd",
        "turn-end" | "agent-end" => "terminal",
        _ => return Ok(Value::Null),
    };
    if host(boundary, Value::Null)? == Value::Bool(true) {
        host("drain", Value::Null)?;
    }
    Ok(Value::Null)
}

fn system_instruction(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let skills = host("hasSkills", Value::Null)? == Value::Bool(true);
    let base = crate::run_engine::host_plan::instruction_base([skills]);
    let base = host(base, Value::Null)?;
    if host("hasTeam", Value::Null)? == Value::Bool(true) {
        let team = host("team", Value::Null)?;
        return Ok(json!(format!(
            "{}\n\n{}",
            base.as_str().unwrap_or_default(),
            team.as_str().unwrap_or_default()
        )));
    }
    Ok(base)
}

pub async fn run(host: &impl Host, signal: &AbortSignal, input: &Value) -> Result<Value, Value> {
    match input.get("operation").and_then(Value::as_str) {
        Some("sessionHookAppendInput") => {
            call(host, signal, "inspect", Value::Null).await?;
            if input.get("hasInput") == Some(&Value::Bool(true)) {
                call(host, signal, "prompt", Value::Null).await?;
                call(host, signal, "append", Value::Null).await?;
            }
            Ok(Value::Null)
        }
        Some("sessionHookAfterBatch") => {
            call(host, signal, "user", Value::Null).await?;
            call(host, signal, "skills", Value::Null).await
        }
        Some("sessionHookRequestError") => {
            let result = call(host, signal, "recovery", Value::Null).await?;
            if call(host, signal, "stopped", Value::Null).await? == Value::Bool(true) {
                return Ok(json!("fail"));
            }
            if result.as_str() == Some("retry") {
                return Ok(result);
            }
            call(host, signal, "user", Value::Null).await
        }
        _ => step(host, signal).await,
    }
}

async fn step(host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
    for effect in ["drain", "compactor"] {
        call(host, signal, effect, Value::Null).await?;
    }
    if call(host, signal, "stopped", Value::Null).await? == Value::Bool(true) {
        return call(host, signal, "proceed", Value::Null).await;
    }
    call(host, signal, "memory", Value::Null).await?;
    if call(host, signal, "user", Value::Null).await?.as_str() != Some("reject") {
        call(host, signal, "prepend", Value::Null).await?;
    }
    Ok(Value::Null)
}
