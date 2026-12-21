#![cfg(feature = "companion-sandbox")]

use ai_agent_sdk::core::sandbox::{self, node::local};
use serde_json::{Value, json};
use std::{cmp::Ordering, error::Error};

#[test]
fn local_confinement_reports_match_typescript() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/sandbox-node/local-profile.json"
    ))?;
    for row in rows {
        let result = row.get("result").ok_or("missing TypeScript recording")?;
        match row.get("variant").and_then(Value::as_str) {
            Some("strict") => {
                let reached = local::enforcement(false, "full");
                let detail = local::enforcement_detail(reached, "full", true).ok_or("enforcement was accepted")?;
                verify_message(result, json!(["linux", ["bwrap"], detail]))?;
            }
            Some("baseline") => verify_message(result, json!(["linux", [], local::DENY_BASELINE]))?,
            Some("partial") => {
                assert_eq!(
                    result.pointer("/value/enforcement"),
                    Some(&json!(local::enforcement(false, "full")))
                );
            }
            Some("custom" | "linux" | "macos") => {
                assert_eq!(
                    result.pointer("/value/enforcement"),
                    Some(&json!(local::enforcement(true, "full")))
                );
            }
            _ => {}
        }
    }
    Ok(())
}

fn verify_message(expected: &Value, input: Value) -> Result<(), Box<dyn Error>> {
    let actual: Value = serde_json::from_str(&sandbox::call("unavailableMessage", &input.to_string(), |_| {
        Ordering::Equal
    }))?;
    assert_eq!(actual.get("value"), expected.pointer("/error/message"));
    Ok(())
}
