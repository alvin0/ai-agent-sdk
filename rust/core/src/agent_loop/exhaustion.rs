use crate::{
    execution::policy::{TurnExhaustion, turn_exhaustion},
    io::bridge::policy::{Effect, Fault},
};
use serde_json::{Value, json};

fn flag(input: &Value, key: &str) -> bool {
    input.get(key) == Some(&Value::Bool(true))
}
fn float(input: &Value, key: &str) -> f64 {
    input.get(key).and_then(Value::as_f64).unwrap_or(f64::INFINITY)
}

fn recovered_only(input: &Value, fx: &mut Effect<'_>, reserve: bool, wall: bool) -> Result<bool, Fault> {
    if !flag(input, "repeatedBefore")
        || !flag(input, "enoughRecovered")
        || fx("eligible", Value::Null)? != true
        || !flag(input, "complete")
        || fx("successful", Value::Null)? != true
        || !flag(input, "idle")
        || !flag(input, "noDeclines")
        || flag(input, "cycle")
        || flag(input, "tokens")
        || reserve
        || flag(input, "usageRequired")
        || flag(input, "usageUnavailable")
        || flag(input, "aborted")
        || wall
        || float(input, "errors") != 0.0
    {
        return Ok(false);
    }
    Ok(fx("steps", Value::Null)?
        .as_f64()
        .is_some_and(|steps| steps < float(input, "maxSteps"))
        && !flag(input, "stop")
        && fx("admitted", Value::Null)? == true)
}

pub fn assess(input: &Value, fx: &mut Effect<'_>) -> Result<Value, Fault> {
    let reserve = flag(input, "reserveCandidate")
        && float(input, "spent")
            >= float(input, "maxTokens") - fx("reserve", Value::Null)?.as_f64().unwrap_or_default();
    let wall = flag(input, "wall") && float(input, "budgeted") > float(input, "remaining");
    let recovered = recovered_only(input, fx, reserve, wall)?;
    let fresh = flag(input, "repeatedBefore")
        && fx("allRepeatedRecovered", Value::Null)? == true
        && flag(input, "complete")
        && !flag(input, "idle")
        && flag(input, "noDeclines");
    if recovered {
        fx("mark", json!(false))?;
    }
    let finalized = flag(input, "finalizing");
    let flags = u16::from(flag(input, "tokens"))
        | u16::from(reserve) << 1
        | u16::from(flag(input, "cycle")) << 2
        | u16::from(wall) << 3
        | u16::from(float(input, "errors") >= float(input, "maxErrors")) << 4
        | u16::from(flag(input, "repeated") && !fresh) << 5
        | u16::from(fx("steps", Value::Null)?.as_f64().unwrap_or_default() >= float(input, "maxSteps")) << 6
        | u16::from(finalized) << 7
        | u16::from(recovered) << 8;
    let exhausted = turn_exhaustion(f64::from(flags)).map_err(|error| Fault::new("Error", error.to_string()))?;
    let reason = match exhausted {
        TurnExhaustion::None => {
            if fresh {
                fx("mark", json!(true))?;
            }
            if !finalized && fx("time", Value::Null)?.as_f64().unwrap_or_default() >= float(input, "maxTime") {
                Some("time")
            } else {
                None
            }
        }
        TurnExhaustion::Tokens => Some("tokens"),
        TurnExhaustion::ToolCycle => Some("tool-call-cycle"),
        TurnExhaustion::ToolCalls => Some("tool-calls"),
        TurnExhaustion::ConsecutiveToolErrors => Some("consecutive-tool-errors"),
        TurnExhaustion::RepeatedToolCall => Some("repeated-tool-call"),
        TurnExhaustion::Steps => Some("steps"),
    };
    Ok(json!({ "exhausted": reason, "reportReserveReached": reserve }))
}
