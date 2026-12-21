#![cfg(feature = "wire-responses")]

use ai_agent_sdk_core::{
    http::SseEvent,
    model::{ProtocolRequest, WireError},
    wire::responses::{ENDPOINT_PATH, Translator, default_dialect, serialize, stringify},
};
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixtures {
    default_dialect: Value,
    serialize_cases: Vec<RequestCase>,
    stream_cases: Vec<StreamCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestCase {
    name: String,
    request: Value,
    dialect: Value,
    wire_json: Option<String>,
    error: Option<WireError>,
}

#[derive(Deserialize)]
struct StreamCase {
    name: String,
    frames: Vec<String>,
    request: Option<ProtocolRequest>,
    chunks: Value,
    error: Option<WireError>,
}

fn fixtures() -> serde_json::Result<Fixtures> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/responses/codec.json"))
}

#[test]
fn request_bytes_match_the_archived_serializer() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures()?;
    assert_eq!(default_dialect(), fixtures.default_dialect);
    assert_eq!(ENDPOINT_PATH, "/responses");
    for fixture in fixtures.serialize_cases {
        let request: ProtocolRequest = serde_json::from_value(fixture.request.clone())?;
        assert_eq!(
            serde_json::to_value(&request)?,
            fixture.request,
            "domain round-trip: {}",
            fixture.name
        );
        let result = serialize(&request, &fixture.dialect);
        match (fixture.wire_json, fixture.error) {
            (Some(wire), None) => assert_eq!(stringify(&result?), wire, "{}", fixture.name),
            (None, Some(error)) => assert_eq!(result.err(), Some(error), "{}", fixture.name),
            _ => return Err(format!("missing expected result: {}", fixture.name).into()),
        }
    }
    Ok(())
}

#[test]
fn stream_chunks_and_errors_match_the_archived_translator() -> Result<(), Box<dyn Error>> {
    for fixture in fixtures()?.stream_cases {
        let mut translator = Translator::new("Fixture", fixture.request.as_ref());
        let mut chunks = Vec::new();
        let result = translate_frames(&mut translator, fixture.frames, &mut chunks);
        assert_eq!(
            stringify(&Value::Array(chunks)),
            stringify(&fixture.chunks),
            "{}",
            fixture.name
        );
        assert_eq!(result.err(), fixture.error, "{}", fixture.name);
    }
    Ok(())
}

fn translate_frames(
    translator: &mut Translator,
    frames: Vec<String>,
    chunks: &mut Vec<Value>,
) -> Result<(), WireError> {
    for data in frames {
        chunks.extend(translator.push(SseEvent {
            event: Some("unused-event-name".into()),
            data,
        })?);
        if translator.is_terminal() {
            break;
        }
    }
    chunks.extend(translator.finish()?);
    Ok(())
}
