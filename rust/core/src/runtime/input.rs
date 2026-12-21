//! Public diagnostics for rejected model input plans.

use crate::io::bridge::{PolicyEffect, PolicyResult, policy_fault};
use serde_json::{Value, json};

pub(super) fn error(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let (code, message) = match input.as_u64() {
        Some(4) => ("INVALID_IMAGE_POLICY", "invalid image policy".into()),
        Some(5) => ("INVALID_DOCUMENT_POLICY", "invalid document policy".into()),
        Some(plan @ (6 | 7)) => {
            let id = host("model", Value::Null)?;
            let id = id.as_str().unwrap_or_default();
            if plan == 6 {
                (
                    "UNSUPPORTED_IMAGE_INPUT",
                    format!("model {id} does not support required image input"),
                )
            } else {
                (
                    "UNSUPPORTED_DOCUMENT_INPUT",
                    format!("model {id} does not support required document input"),
                )
            }
        }
        _ => return Err(policy_fault("Error", "Unknown rejected model input plan")),
    };
    Err(json!({"name": "ModelError", "code": code, "message": message}))
}
