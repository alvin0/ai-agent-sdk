mod bus;
mod bus_config;
mod capture;
pub mod companion;
mod effects;
mod flush;
mod logger;
mod project_host;
mod projection;
mod shutdown;

use crate::io::bridge::sync_policy::{Fault, Host};
use crate::observation::string;
use serde_json::{Value, json};

pub use effects::{export, task};
pub use flush::run as flush;
pub use projection::{log, metrics, trace};
pub use shutdown::run as shutdown;

/// Produce the receipt for a checkpoint that required a flush.
pub fn checkpoint_receipt(event_id: &str, boundary: Option<&str>) -> Value {
    let input = match boundary {
        Some(boundary) => json!({"eventId": event_id, "status": "accepted", "boundary": boundary}),
        None => json!({
            "eventId": event_id, "status": "rejected", "boundary": "none", "reason": "exporter-unavailable"
        }),
    };
    bus::receipt(&input)
}

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    Ok(match operation {
        "projectTraceHost" | "projectLogHost" | "projectMetricsHost" => {
            return project_host::project(operation, host);
        }
        "loggerEvent" => return logger::event(input, host),
        "loggerCorrelation" => return logger::correlation(host),
        "traceIncluded" => json!(projection::trace_included(string(Some(input)))),
        "logIncluded" => json!(input == "sdk.log"),
        "projectTrace" => trace(input),
        "projectLog" => log(input),
        "projectMetrics" => metrics(input),
        "loggerPriority" => logger_priority(input),
        "exportAck" => ack(input),
        "testExporter" => test_export(input),
        "memoryExporterId" => {
            if crate::provider_http::policy::js_trim(string(Some(input))).is_empty() {
                return Err(Fault::invalid("memory exporter id must be non-empty"));
            }
            input.clone()
        }
        "processor" | "redactor" | "openSpan" | "health" | "spanEnd" | "stage" | "capture" => {
            return host(operation, input.clone());
        }
        "busCapture" | "busEnqueue" | "busStage" | "busApplyProcessors" | "busHealth" => {
            return capture::dispatch(operation, input, host);
        }
        "busOptions" | "busRegistrations" | "busProcessors" | "busRedactors" => {
            return bus_config::dispatch(operation, input, host);
        }
        operation if operation.starts_with("bus") || operation == "safeFailure" => {
            return bus::dispatch(operation, input);
        }
        operation if operation.contains('.') => return companion::dispatch(operation, input, host),
        _ => return Err(Fault::invalid("unknown observation policy operation")),
    })
}

fn logger_priority(input: &Value) -> Value {
    let log_level = level(string(input.get(0)));
    let minimum = level(string(input.get(1)));
    if let (Some(log_level), Some(minimum)) = (log_level, minimum)
        && log_level < minimum
    {
        return Value::Null;
    }
    json!(match log_level {
        Some(0 | 1) => "verbose",
        Some(4 | 5) => "critical",
        _ => "normal",
    })
}

fn level(value: &str) -> Option<usize> {
    ["trace", "debug", "info", "warn", "error", "fatal"]
        .iter()
        .position(|level| *level == value)
}

fn ack(input: &Value) -> Value {
    let reject = input.get("reject") == Some(&Value::Bool(true));
    let id = string(input.get("batchId"));
    let id = if reject { format!("{id}-wrong") } else { id.into() };
    json!({
        "batchId": id,
        "accepted": !reject,
        "retryable": input.get("retryable"),
    })
}

fn test_export(input: &Value) -> Value {
    let remaining = input.as_f64().filter(|number| *number > 0.0);
    remaining.map_or(Value::Null, |number| json!(number - 1.0))
}
