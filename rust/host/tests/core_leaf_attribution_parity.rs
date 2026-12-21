use ai_agent_sdk::core::leaf;
use serde_json::value::RawValue;

#[derive(serde::Deserialize)]
struct Recording {
    identity: Box<RawValue>,
    #[serde(rename = "userAgent")]
    user_agent: Box<RawValue>,
    headers: Box<RawValue>,
}

#[test]
fn request_attribution_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Recording> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/http/attribution.json"))?;
    for row in rows {
        for (operation, expected) in [("userAgent", row.user_agent), ("attributionHeaders", row.headers)] {
            let actual = leaf::binding(operation, row.identity.get(), |_, _| Ok(String::new()))?;
            let actual: std::collections::BTreeMap<String, Box<RawValue>> = serde_json::from_str(&actual)?;
            let output = actual.get("value").ok_or("missing attribution result")?;
            if operation == "userAgent" {
                assert_eq!(output.get(), expected.get());
            } else {
                let actual: std::collections::BTreeMap<String, Box<RawValue>> = serde_json::from_str(output.get())?;
                let expected: std::collections::BTreeMap<String, Box<RawValue>> = serde_json::from_str(expected.get())?;
                assert_eq!(
                    actual.get("user-agent").map(|value| value.get()),
                    expected.get("user-agent").map(|value| value.get()),
                );
            }
        }
    }
    Ok(())
}
