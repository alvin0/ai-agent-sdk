use ai_agent_sdk_core::team::{Receipts, compact_results as report};
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_compact_team_receipts() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/results-glue.json"))?;
    let mut receipts = Receipts::default();
    let text = Value::String(format!("first\n{}\nlast", "\"".repeat(80)));
    let structured = json!({"item":"☕".repeat(30)});
    let serialized = Value::String(structured.to_string());
    let error = json!("try again");
    let compact = report::compact(112.0, |budget| {
        let budget = budget.to_string().parse().unwrap_or(usize::MAX);
        let mut fields = json!({"text":report::shorten(&text, budget),"error":report::shorten(&error, budget)});
        let fields = fields.as_object_mut().ok_or("Invalid report fields")?;
        if report::fits(serialized.as_str().unwrap_or_default(), budget) {
            fields.insert("structured".into(), structured.clone());
        } else {
            fields.insert("structuredTruncated".into(), json!(true));
            fields.insert("structuredPreview".into(), json!(report::shorten(&serialized, budget)));
        }
        let output = json!(fields);
        let bytes = output.to_string().len();
        Ok::<_, Box<dyn Error>>((output, bytes))
    })?;
    let mut row = json!({"worker": "worker", "status": "failed"});
    row.as_object_mut()
        .ok_or("Expected receipt object")?
        .extend(compact.as_object().ok_or("Expected report fields")?.clone());
    assert!(receipt(&mut receipts, "claim", "lead")?);
    let duplicate = receipt(&mut receipts, "claim", "lead")?
        .then_some(row.clone())
        .into_iter()
        .collect::<Vec<_>>();
    assert!(receipt(&mut receipts, "claim", "peer")?);
    let released = receipt(&mut receipts, "release", "peer")?;
    let reopened = receipt(&mut receipts, "claim", "peer")?
        .then_some(row.clone())
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(
        expected,
        json!({"compact":[row],"duplicate":duplicate,"released":released,"reopened":reopened})
    );
    Ok(())
}

fn receipt(receipts: &mut Receipts, op: &str, recipient: &str) -> Result<bool, Box<dyn Error>> {
    let command = json!({"op":op,"recipient":recipient,"worker":"worker","id":1});
    Ok(serde_json::from_str(&receipts.apply(&command.to_string())?)?)
}
