use ai_agent_sdk::core::provider_http::policy::dispatch;
use serde_json::Value;
use std::{error::Error, io};

#[test]
fn replays_typescript_configuration_facts() -> Result<(), Box<dyn Error>> {
    let recording = include_str!("../../../tests/fixtures/parity/provider-http/js-configuration.json");
    for record in serde_json::from_str::<Vec<Value>>(recording)? {
        let operation = record
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing fixture operation"))?;
        let input = record
            .get("input")
            .ok_or_else(|| io::Error::other("missing fixture input"))?;
        let actual = dispatch(operation, input, &mut |effect, _| {
            assert!(effect.is_empty(), "unexpected effect: {effect}");
            Ok(Value::Null)
        });
        if let Some(error) = record.get("error") {
            assert_eq!(
                actual.err().map(serde_json::to_value).transpose()?.as_ref(),
                Some(error)
            );
        } else {
            assert_eq!(actual.ok().as_ref(), record.get("output"));
        }
    }
    Ok(())
}
