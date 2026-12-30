//! Public application attribution, compared to the TypeScript identity helpers.
use ai_agent_sdk::AppIdentity;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Example {
    identity: Identity,
    user_agent: String,
    headers: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Identity {
    product: String,
    version: String,
    url: String,
}

#[test]
fn application_headers_match_typescript() -> Result<(), Box<dyn std::error::Error>> {
    #[derive(Deserialize)]
    struct Fixture {
        identities: Vec<Example>,
    }
    let Fixture { identities: cases } = serde_json::from_str(include_str!("pool.json"))?;
    assert_eq!(cases.len(), 3);
    for (index, case) in cases.into_iter().enumerate() {
        let identity = AppIdentity {
            product: &case.identity.product,
            version: &case.identity.version,
            url: &case.identity.url,
        };
        if index == 0 {
            assert_eq!(identity, AppIdentity::default());
        }
        assert_eq!(identity.user_agent(), case.user_agent);
        let mut headers = identity.attribution_headers();
        assert_eq!(headers, case.headers);
        headers.clear();
        assert_eq!(identity.attribution_headers(), case.headers);
    }
    Ok(())
}
