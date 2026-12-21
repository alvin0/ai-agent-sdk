use ai_agent_sdk::core::accounting::{policy::usage_diagnostic, usage::usage_totals};
use serde_json::Value;
use std::error::Error;

const FIXTURE: &str = include_str!("../../../tests/fixtures/parity/accounting/usage-glue.json");

#[test]
fn replays_typescript_usage_diagnostics_and_totals() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(FIXTURE)?;
    let rows = get(&fixture, "decisions").as_array().ok_or("decisions")?;
    for row in rows {
        let action = get(row, "action").as_f64().ok_or("action")?;
        let report = get(row, "report");
        let expected = get(row, "result");
        let first_error = get(row, "errors").get(0).ok_or("first error")?;
        let already_missing = get(get(report, "error"), "code").as_str() == Some("USAGE_MISSING");
        let diagnostic = usage_diagnostic(action, already_missing);
        assert_eq!(
            diagnostic.map_or("PRIOR", |diagnostic| diagnostic.code()),
            get(first_error, "code")
        );
        if let Some(diagnostic) = diagnostic {
            assert_eq!(diagnostic.message(), get(first_error, "message"));
        }
        assert_eq!(report, get(expected, "accepted"));
        assert_eq!(action == 2.0, *get(expected, "usageRequired"));
    }
    assert_eq!(usage_totals(get(&fixture, "reported")), *get(&fixture, "totals"));
    Ok(())
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}
