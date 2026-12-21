#![cfg(any(feature = "wire-anthropic-messages", feature = "wire-gemini-interactions"))]

use ai_agent_sdk_core::model::WireError;
use serde::Deserialize;
use serde_json::Value;
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixtures {
    default_dialect: Value,
    endpoint_path: String,
    #[cfg(feature = "wire-anthropic-messages")]
    #[serde(default)]
    header_cases: Vec<HeaderCase>,
    serialize_cases: Vec<RequestCase>,
    stream_cases: Vec<StreamCase>,
}

#[cfg(feature = "wire-anthropic-messages")]
#[derive(Deserialize)]
struct HeaderCase {
    dialect: Value,
    headers: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestCase {
    name: String,
    request_json: String,
    dialect: Value,
    wire_json: Option<String>,
    error: Option<WireError>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StreamCase {
    name: String,
    display_name: String,
    frames: Vec<Frame>,
    controls: Option<Value>,
    chunks_json: String,
    error: Option<WireError>,
}

#[derive(Deserialize)]
struct Frame {
    event: Option<String>,
    data: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Push {
    // Keep the JSON array's original bytes and any isolated UTF-16 units.
    chunks: Box<serde_json::value::RawValue>,
    terminal: bool,
}

#[derive(Deserialize)]
struct Envelope<T> {
    value: Option<T>,
    error: Option<WireError>,
}

impl<T> Envelope<T> {
    fn result(self) -> Result<Result<T, WireError>, Box<dyn Error>> {
        match (self.value, self.error) {
            (Some(value), None) => Ok(Ok(value)),
            (None, Some(error)) => Ok(Err(error)),
            _ => Err("Expected a single value or error from the codec".into()),
        }
    }
}

fn requests(fixtures: &Fixtures, serialize: fn(&str, &str) -> String) -> Result<(), Box<dyn Error>> {
    for fixture in &fixtures.serialize_cases {
        let result = serialize(&fixture.request_json, &fixture.dialect.to_string());
        let envelope = serde_json::from_str::<Envelope<Box<serde_json::value::RawValue>>>(&result)?.result()?;
        match (envelope, &fixture.wire_json, &fixture.error) {
            (Ok(value), Some(expected), None) => assert_eq!(value.get(), expected, "{}", fixture.name),
            (Err(error), None, Some(expected)) => assert_eq!(&error, expected, "{}", fixture.name),
            (actual, _, _) => return Err(format!("Unexpected result for {}: {actual:?}", fixture.name).into()),
        }
    }
    Ok(())
}

trait CodecTranslator {
    fn new(display_name: String, controls: Option<&str>) -> Self;
    fn push(&mut self, event: Option<String>, data: String) -> String;
    fn finish(&mut self) -> String;
}

macro_rules! fixture_translator {
    ($translator:ty) => {
        impl CodecTranslator for $translator {
            fn new(display_name: String, controls: Option<&str>) -> Self {
                Self::new(display_name, controls)
            }
            fn push(&mut self, event: Option<String>, data: String) -> String {
                self.push(event, data)
            }
            fn finish(&mut self) -> String {
                self.finish()
            }
        }
    };
}

fn streams<T: CodecTranslator>(fixtures: Fixtures) -> Result<(), Box<dyn Error>> {
    for fixture in fixtures.stream_cases {
        let (chunks, failure) = translate::<T>(&fixture)?;
        assert_eq!(
            format!("[{}]", chunks.join(",")),
            fixture.chunks_json,
            "{}",
            fixture.name
        );
        assert_eq!(failure, fixture.error, "{}", fixture.name);
    }
    Ok(())
}

fn translate<T: CodecTranslator>(fixture: &StreamCase) -> Result<(Vec<String>, Option<WireError>), Box<dyn Error>> {
    let controls = fixture.controls.as_ref().map(Value::to_string);
    let mut translator = T::new(fixture.display_name.clone(), controls.as_deref());
    let mut chunks = Vec::new();
    for frame in &fixture.frames {
        let result = translator.push(frame.event.clone(), frame.data.clone());
        let pushed = serde_json::from_str::<Envelope<Push>>(&result)?.result()?;
        let push = match pushed {
            Ok(push) => push,
            Err(error) => return Ok((chunks, Some(error))),
        };
        append_chunks(&mut chunks, &push.chunks)?;
        if push.terminal {
            break;
        }
    }
    let result = translator.finish();
    match serde_json::from_str::<Envelope<Box<serde_json::value::RawValue>>>(&result)?.result()? {
        Ok(last) => {
            append_chunks(&mut chunks, &last)?;
            Ok((chunks, None))
        }
        Err(error) => Ok((chunks, Some(error))),
    }
}

fn append_chunks(chunks: &mut Vec<String>, raw: &serde_json::value::RawValue) -> serde_json::Result<()> {
    // Serde's RawValue retains the original frame escapes without interpreting its strings.
    let parts = serde_json::from_str::<Vec<Box<serde_json::value::RawValue>>>(raw.get())?;
    chunks.extend(parts.iter().map(|part| part.get().to_owned()));
    Ok(())
}

#[cfg(feature = "wire-anthropic-messages")]
mod anthropic {
    use super::*;
    use ai_agent_sdk_core::wire::anthropic as codec;

    fixture_translator!(codec::BindingTranslator);

    fn fixtures() -> serde_json::Result<Fixtures> {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/parity/anthropic-messages/codec.json"
        ))
    }

    #[test]
    fn archived_requests() -> Result<(), Box<dyn Error>> {
        let fixtures = fixtures()?;
        assert_eq!(codec::default_dialect(), fixtures.default_dialect);
        assert_eq!(codec::ENDPOINT_PATH, fixtures.endpoint_path);
        for case in &fixtures.header_cases {
            assert_eq!(codec::headers(&case.dialect), case.headers);
        }
        requests(&fixtures, codec::serialize_json)
    }

    #[test]
    fn archived_streams() -> Result<(), Box<dyn Error>> {
        streams::<codec::BindingTranslator>(fixtures()?)
    }
}

#[cfg(feature = "wire-gemini-interactions")]
mod gemini {
    use super::*;
    use ai_agent_sdk_core::wire::gemini as codec;

    fixture_translator!(codec::BindingTranslator);

    fn fixtures() -> serde_json::Result<Fixtures> {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/parity/gemini-interactions/codec.json"
        ))
    }

    #[test]
    fn archived_requests() -> Result<(), Box<dyn Error>> {
        let fixtures = fixtures()?;
        assert_eq!(codec::default_dialect(), fixtures.default_dialect);
        assert_eq!(codec::ENDPOINT_PATH, fixtures.endpoint_path);
        requests(&fixtures, codec::serialize_json)
    }

    #[test]
    fn archived_streams() -> Result<(), Box<dyn Error>> {
        streams::<codec::BindingTranslator>(fixtures()?)
    }
}
