use super::{
    is_safe_integer,
    policy::{Boundary, delivery_plan},
};
use crate::{
    io::bridge::policy::{Effect, Fault},
    provider_http::policy::js_trim,
};
use serde_json::{Value, json};

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "ledgerUsagePolicy" => usage_policy(host),
        "ledgerDeliveryMode" => {
            if matches!(input.as_str(), Some("operational" | "reliable" | "audit")) {
                return Ok(input.clone());
            }
            Err(Fault::new("TypeError", "observation delivery mode is invalid"))
        }
        "ledgerReceipt" | "ledgerDeliveryMerge" => Ok(update(operation, input)),
        "ledgerDeliverySummary" => Ok(summary(input)),
        _ => Err(Fault::new("TypeError", "Unknown ledger delivery operation")),
    }
}

pub(crate) fn estimator_id(id: &str) -> Result<(), &'static str> {
    if js_trim(id).is_empty() {
        Err("estimate usage policy requires an estimator with a non-empty id")
    } else {
        Ok(())
    }
}

pub(crate) fn usage_policy(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let supplied_mode = host("onMissing", Value::Null)?;
    let mode = if supplied_mode.is_null() {
        "warn"
    } else {
        supplied_mode.as_str().unwrap_or_default()
    };
    if !matches!(mode, "warn" | "estimate" | "fail") {
        return Err(Fault::new("TypeError", "usage policy onMissing is invalid"));
    }
    if mode == "estimate" {
        let id = host("estimatorId", Value::Null)?;
        if estimator_id(id.as_str().unwrap_or_default()).is_err() || host("estimatorPresent", Value::Null)? != true {
            return Err(Fault::new(
                "TypeError",
                "estimate usage policy requires an estimator with a non-empty id",
            ));
        }
    }
    let supplied_timeout = host("estimateTimeoutMs", Value::Null)?;
    let timeout = if supplied_timeout.is_null() {
        30_000.0
    } else {
        supplied_timeout.as_f64().unwrap_or_default()
    };
    if timeout < 1.0 || !is_safe_integer(timeout) {
        return Err(Fault::new(
            "RangeError",
            "estimateTimeoutMs must be a positive safe integer",
        ));
    }
    if timeout > 2_147_483_647.0 {
        return Err(Fault::new("RangeError", "estimateTimeoutMs exceeds the timer range"));
    }
    Ok(json!({"onMissing":mode,"estimateTimeoutMs":timeout}))
}

pub(crate) fn update(operation: &str, input: &Value) -> Value {
    let tracker = field(input, "tracker");
    let next = field(input, "next");
    let prior = field(tracker, "reached");
    let (accepted, rejected, pending, reached) = if operation == "ledgerDeliveryMerge" {
        (
            number(next, "acceptedCritical"),
            number(next, "rejectedCritical"),
            number(next, "pendingCritical"),
            field(next, "reachedBoundary"),
        )
    } else if field(next, "status") == "accepted" {
        (1.0, 0.0, 0.0, field(next, "boundary"))
    } else {
        (0.0, 1.0, 0.0, prior)
    };
    json!({
        "accepted":number(tracker,"accepted")+accepted,
        "rejected":number(tracker,"rejected")+rejected,
        "pending":number(tracker,"pending")+pending,
        "reached":if boundary(reached) > boundary(prior) { reached } else { prior },
    })
}

pub(crate) fn summary(input: &Value) -> Value {
    let tracker = field(input, "tracker");
    let mode = field(input, "mode");
    let plan = delivery_plan(
        boundary(field(tracker, "reached")),
        *mode == "operational",
        number(tracker, "rejected"),
        number(tracker, "pending"),
    );
    json!({
        "mode":mode,"requiredBoundary":name(plan.required),"reachedBoundary":field(tracker,"reached"),
        "complete":plan.complete,"acceptedCritical":field(tracker,"accepted"),
        "rejectedCritical":field(tracker,"rejected"),"pendingCritical":field(tracker,"pending"),
    })
}

fn boundary(value: &Value) -> Boundary {
    match value.as_str() {
        Some("remote-acknowledged") => Boundary::RemoteAcknowledged,
        Some("local-durable") => Boundary::LocalDurable,
        _ => Boundary::None,
    }
}

fn name(boundary: Boundary) -> &'static str {
    match boundary {
        Boundary::None => "none",
        Boundary::LocalDurable => "local-durable",
        Boundary::RemoteAcknowledged => "remote-acknowledged",
    }
}

fn field<'a>(value: &'a Value, field: &str) -> &'a Value {
    value.get(field).unwrap_or(&Value::Null)
}

fn number(value: &Value, key: &str) -> f64 {
    field(value, key).as_f64().unwrap_or_default()
}
