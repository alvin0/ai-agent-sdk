use ai_agent_sdk_core::composition::dispatch;
use serde_json::{Value, json};
use std::error::Error;

#[test]
fn replays_recorded_author_discriminants() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/agent-author-route.json"
    ))?;
    assert!(!cases.is_empty());
    for case in cases {
        let fact = case.get("fact").ok_or("author fact is missing")?;
        let outcome = case.get("outcome").ok_or("author outcome is missing")?;
        let callback_error = json!({"handle": 0});
        let mut reads = 0;
        let result = dispatch("agentAuthorRoute", &Value::Null, &mut |effect, _| {
            assert_eq!(effect, "modelKind");
            reads += 1;
            if fact == "accessor" {
                Err(callback_error.clone())
            } else {
                Ok(fact.clone())
            }
        });
        assert_eq!(reads, 1);
        match result {
            Ok(route) => assert_eq!(Some(&route), outcome.get("family")),
            Err(error) if fact == "accessor" => assert_eq!(error, callback_error),
            Err(error) => {
                assert_eq!(error.get("name"), outcome.get("name"));
                assert_eq!(error.get("message"), outcome.get("message"));
            }
        }
    }
    Ok(())
}
