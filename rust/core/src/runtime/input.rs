//! Public diagnostics for rejected model input plans.

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(super) fn error(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    use crate::model_limits::ModelInputPlan;
    let plan = match input.as_u64() {
        Some(4) => ModelInputPlan::InvalidImagePolicy,
        Some(5) => ModelInputPlan::InvalidDocumentPolicy,
        Some(6) => ModelInputPlan::RequireImage,
        Some(7) => ModelInputPlan::RequireDocument,
        _ => return Err(policy_fault("Error", "Unknown rejected model input plan")),
    };
    let model = if matches!(plan, ModelInputPlan::RequireImage | ModelInputPlan::RequireDocument) {
        host("model", Value::Null)?
    } else {
        Value::Null
    };
    let (code, message) = plan.failure(model.as_str().unwrap_or_default());
    Err(json!({"name": "ModelError", "code": code, "message": message}))
}
