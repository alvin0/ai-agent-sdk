use ai_agent_sdk::core::protocol::window::WindowedAdmission;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(serde::Deserialize)]
struct Recording {
    limits: (f64, f64),
    actions: Vec<Vec<Value>>,
    results: Vec<Value>,
}

#[test]
fn windowed_stream_admission_matches_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/stream/windowed-admission.json"
    ))?;
    for row in rows {
        let mut core = WindowedAdmission::new(row.limits.0, row.limits.1);
        let mut ids = HashMap::new();
        let mut actual = Vec::new();
        for action in row.actions {
            let name = action.first().and_then(Value::as_str).ok_or("missing action")?;
            let value = action.get(1).unwrap_or(&Value::Null);
            let answer = match name {
                "check" => json!(core.check(value.as_f64().unwrap_or_default())),
                "isClosed" => json!(
                    ids.get(value.as_str().unwrap_or_default())
                        .is_some_and(|id| core.is_closed(*id))
                ),
                "close" => {
                    let next = f64::from(u32::try_from(ids.len())?);
                    core.close(*ids.entry(value.as_str().unwrap_or_default().to_owned()).or_insert(next));
                    Value::Null
                }
                "finish" => {
                    core.finish();
                    Value::Null
                }
                _ => return Err("unknown recorded action".into()),
            };
            actual.push(answer);
        }
        for (actual, expected) in actual.iter().zip(&row.results) {
            if let Some(number) = expected.as_f64() {
                assert_eq!(actual.as_f64(), Some(number));
            } else {
                assert_eq!(actual, expected);
            }
        }
    }
    Ok(())
}
