use ai_agent_sdk_core::public_types::companions::{
    protocol_anthropic_messages::wire as anthropic, protocol_gemini_interactions::wire as gemini,
    protocol_openai_chat_completions::wire as chat, protocol_responses::wire as responses,
    provider_http::protocol_runtime_types::ProtocolSseEvent,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodecFixture {
    serialize_cases: Vec<SerializeCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SerializeCase {
    name: String,
    wire_json: Option<String>,
}

fn normalize_numbers(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64()),
        Value::Array(values) => Value::Array(values.into_iter().map(normalize_numbers).collect()),
        Value::Object(entries) => Value::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key, normalize_numbers(value)))
                .collect(),
        ),
        value => value,
    }
}

fn check_request<T: DeserializeOwned + Serialize>(fixture: &str, cases: &[&str]) -> Result<(), Box<dyn Error>> {
    let fixture: CodecFixture = serde_json::from_str(fixture)?;
    for name in cases {
        let wire = fixture
            .serialize_cases
            .iter()
            .find(|case| &case.name == name)
            .and_then(|case| case.wire_json.as_deref())
            .ok_or_else(|| format!("missing wire fixture: {name}"))?;
        let expected = normalize_numbers(serde_json::from_str(wire)?);
        let request: T = serde_json::from_str(wire).map_err(|error| format!("{name}: {error}"))?;
        let actual = normalize_numbers(serde_json::to_value(request)?);
        assert_eq!(actual, expected, "{name}");
    }
    Ok(())
}

#[test]
fn response_requests_round_trip_archived_wire_shapes() -> Result<(), Box<dyn Error>> {
    check_request::<responses::WireRequest>(
        include_str!("../../../tests/fixtures/parity/responses/codec.json"),
        &["full request and ordered options", "optional fields omitted"],
    )
}

#[test]
fn chat_requests_round_trip_archived_wire_shapes() -> Result<(), Box<dyn Error>> {
    check_request::<chat::WireRequest>(
        include_str!("../../../tests/fixtures/parity/openai-chat-completions/codec.json"),
        &[
            "ordered generation, tools and schema",
            "grouped messages and verbatim tool arguments",
        ],
    )
}

#[test]
fn anthropic_requests_round_trip_archived_wire_shapes() -> Result<(), Box<dyn Error>> {
    check_request::<anthropic::WireRequest>(
        include_str!("../../../tests/fixtures/parity/anthropic-messages/codec.json"),
        &[
            "marks the system prompt, the last tool, and everything but the newest message",
            "replays an Anthropic server search and its encrypted result unchanged",
        ],
    )
}

#[test]
fn gemini_requests_round_trip_archived_wire_shapes() -> Result<(), Box<dyn Error>> {
    check_request::<gemini::WireRequest>(
        include_str!("../../../tests/fixtures/parity/gemini-interactions/codec.json"),
        &[
            "maps generation controls, function tools, and exact tool selection",
            "supports bare Google Search but fails closed for unsupported options and image generation",
        ],
    )
}

#[test]
fn json_absence_differs_from_null_and_gemini_stream_is_fixed_true() -> serde_json::Result<()> {
    let absent = json!({"data": "{}"});
    let event: ProtocolSseEvent = serde_json::from_value(absent.clone())?;
    assert_eq!(event.event, None);
    assert_eq!(serde_json::to_value(event)?, absent);
    assert!(serde_json::from_value::<ProtocolSseEvent>(json!({"event": null, "data": "{}"})).is_err());

    let with_null = json!({"input_tokens_details": null});
    let usage: responses::WireUsage = serde_json::from_value(with_null.clone())?;
    assert!(usage.input_tokens_details.is_some());
    assert_eq!(serde_json::to_value(usage)?, with_null);

    let request = json!({"model": "fixture", "input": [], "stream": false, "store": false, "generation_config": {}});
    assert!(serde_json::from_value::<gemini::WireRequest>(request).is_err());
    Ok(())
}

#[test]
fn open_records_separate_known_fields_and_preserve_extensions() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::companions::{
        mcp::client_api_types::McpToolResultValue, provider_http::transport_bridge_types::LogPayload,
    };

    let value = json!({"content": [], "structuredContent": null, "extra": {"ok": true}});
    let tool: McpToolResultValue = serde_json::from_value(value.clone())?;
    assert!(!tool.right.contains_key("content"));
    assert_eq!(serde_json::to_value(tool)?, value);

    let value = json!({"timestampMs": 1.0, "extra": {"ok": true}});
    let log: LogPayload = serde_json::from_value(value.clone())?;
    assert!(!log.right.contains_key("timestampMs"));
    assert_eq!(serde_json::to_value(log)?, value);
    Ok(())
}

#[test]
fn generation_and_embedding_subsets_validate_membership() -> serde_json::Result<()> {
    use ai_agent_sdk_core::public_types::companions::testkit::{
        provider_embedding_types::{EmbeddingConformanceCheckId, EmbeddingConformanceScenario},
        provider_types::{ProviderConformanceScenario, ProviderGenerationScenario},
    };

    let embedding: EmbeddingConformanceScenario = serde_json::from_value(json!("generation-only-plugin"))?;
    assert_eq!(
        embedding.into_inner(),
        ProviderConformanceScenario::GenerationOnlyPlugin
    );
    assert!(serde_json::from_value::<EmbeddingConformanceScenario>(json!("success")).is_err());
    assert!(serde_json::from_value::<ProviderGenerationScenario>(json!("embedding-success")).is_err());
    assert!(serde_json::from_value::<EmbeddingConformanceCheckId>(json!("success")).is_err());
    Ok(())
}
