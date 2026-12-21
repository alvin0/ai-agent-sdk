use ai_agent_sdk::core::accounting::terminal::prepare_terminal;
use serde_json::Value;
use std::error::Error;

#[test]
fn replays_typescript_terminal_projection() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/accounting/terminal-projection.json"
    ))?;
    for row in rows {
        let report = row.get("report").ok_or("report")?;
        let sources = row.get("sources").ok_or("sources")?;
        let result = prepare_terminal(report, sources);
        if let Some(error) = row.get("error") {
            assert_eq!(
                Some(
                    result
                        .err()
                        .ok_or("expected an invalid terminal record")?
                        .to_string()
                        .as_str()
                ),
                error.get("message").and_then(Value::as_str)
            );
        } else {
            let (record, bytes) = result?;
            assert_eq!(Some(&record), row.get("record"));
            assert_eq!(Some(bytes), row.get("bytes").and_then(Value::as_f64));
        }
    }
    Ok(())
}
