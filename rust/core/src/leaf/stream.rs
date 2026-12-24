use super::retry::read_number;
use crate::{
    io::{AbortSignal, Host, HostError, bridge::policy::Fault},
    js_json_utf16::{from_units, units},
};
use futures_util::future::{Either, select};
use serde_json::{Value, json};

pub(super) fn accumulate(text: &mut Vec<u16>, operation: &str, input: &Value) -> Result<Value, Fault> {
    match operation {
        "appendText" => {
            text.extend(units(input.as_str().unwrap_or_default()));
            Ok(Value::Null)
        }
        "textLength" => Ok(json!(text.len())),
        "text" => Ok(json!(from_units(text.iter().copied()))),
        _ => Err(Fault::new("TypeError", "Unknown text accumulator operation")),
    }
}

/// Run one pull or teardown of a stream, suspending the shorter-lived effect.
pub async fn watch(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let time = read_number(input);
    let teardown = operation == "streamTeardown";
    let callback = if teardown { "close" } else { "next" };
    let wait = std::pin::pin!(host.sleep(timer_delay(time), signal));
    let work = std::pin::pin!(host.call(callback, Value::Null, signal));
    let timer = match select(work, wait).await {
        Either::Left((_closed, _)) if teardown => return Ok(Value::Null),
        Either::Left((read, _)) => return read,
        Either::Right((timer, _)) => timer,
    };
    timer?;
    let message = if teardown {
        let limit = ryu_js::Buffer::new().format(time).to_owned();
        json!(format!("stream source ignored cancellation for more than {limit}ms"))
    } else {
        Value::Null
    };
    host.call("timeout", message, signal).await
}

fn timer_delay(ms: f64) -> u64 {
    if !(1.0..=2_147_483_647.0).contains(&ms) {
        return 1;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Web timers truncate positive delays to integer milliseconds"
    )]
    let delay = ms as u64;
    delay
}
