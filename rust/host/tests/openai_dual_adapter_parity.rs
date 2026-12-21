use ai_agent_sdk::core::provider_http::policy::dispatch;
use serde_json::{Value, json};
use std::{error::Error, io};

#[test]
fn replays_openai_dual_adapter_routes() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-openai/dual-adapter.json"
    ))?;
    let models = json!([{"id": "r"}, {"id": "c", "api": "chat-completions"}]);
    let selection = dispatch(
        "openai.generationRoutes",
        &json!(["responses", 2]),
        &mut |effect, index| {
            let model = index
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .and_then(|index| models.get(index));
            Ok(match effect {
                "id" => model.and_then(|model| model.get("id")).cloned().unwrap_or_default(),
                _ => model
                    .and_then(|model| model.get("api"))
                    .map_or_else(|| json!([]), |api| json!([api])),
            })
        },
    )
    .map_err(|error| io::Error::other(format!("{error:?}")))?;
    let calls = recording
        .get("calls")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing calls"))?;
    for call in calls
        .iter()
        .filter(|call| call.get(0).and_then(Value::as_str) == Some("stream"))
    {
        let model = call.get(2);
        let endpoint = selection
            .get("apis")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|route| route.get(0) == model)
            .and_then(|route| route.get(1))
            .or_else(|| selection.get("defaultApi"));
        assert_eq!(call.get(1), endpoint);
    }
    let catalog = ["responses", "chat"]
        .into_iter()
        .flat_map(|name| selection.get(name).and_then(Value::as_array).into_iter().flatten())
        .filter_map(|index| {
            let n = usize::try_from(index.as_u64()?).ok()?;
            Some(json!({"id": models.get(n)?.get("id")?}))
        })
        .collect::<Vec<_>>();
    assert_eq!(recording.get("listed"), Some(&json!(catalog)));
    assert_eq!(recording.pointer("/catalog/models"), Some(&json!(catalog)));
    Ok(())
}
