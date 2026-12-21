use serde_json::{Value, json};

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The range and integral checks prove the conversion exact"
)]
pub(crate) fn counter(left: f64, right: f64) -> u64 {
    const MAX: u64 = 9_007_199_254_740_991;
    let total = left + right;
    if total >= 0.0 && crate::accounting::is_safe_integer(total) {
        total as u64
    } else {
        MAX
    }
}

pub(super) fn preflight_failure(input: &Value) -> Value {
    let aborted = input.get("aborted") == Some(&Value::Bool(true));
    let code = if aborted {
        "CAPABILITY_STARTUP_ABORTED"
    } else {
        input
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("CAPABILITY_STARTUP_FAILED")
    };
    let mut result = json!({
        "failureCode": code, "stage": "preflight", "reason": if aborted { "aborted" } else { "invalid" }
    });
    if let Some(conflict) = input.get("conflict")
        && let Some(fields) = result.as_object_mut()
    {
        fields.insert("conflict".into(), conflict.clone());
    }
    result
}
