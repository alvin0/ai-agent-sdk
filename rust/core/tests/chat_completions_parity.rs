#![cfg(feature = "wire-openai-chat-completions")]

use ai_agent_sdk_core::wire::chat::{BindingTranslator, operation_json, serialize_json};
use serde::Deserialize;
use serde_json::{Value, json};
use std::error::Error;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixtures {
    default_dialect: Value,
    endpoint: String,
    serialize_cases: Vec<RequestCase>,
    stream_cases: Vec<StreamCase>,
    error_cases: Vec<ErrorCase>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RequestCase {
    name: String,
    request_json: String,
    dialect: Value,
    wire_json: Option<String>,
    error: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StreamCase {
    name: String,
    frames: Vec<String>,
    options: Option<Value>,
    chunks_json: String,
    non_finite: Option<Value>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct ErrorCase {
    operation: String,
    args: Vec<Value>,
    value: Value,
}

fn fixtures() -> serde_json::Result<Fixtures> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/openai-chat-completions/codec.json"
    ))
}

#[test]
fn request_bytes_match_the_archived_serializer() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures()?;
    assert_eq!(
        operation_json("metadata", "null"),
        format!("{{\"value\":{}}}", fixtures.default_dialect)
    );
    assert_eq!(
        operation_json("endpointPath", &json!({"path":"/deployment/chat"}).to_string()),
        json!({"value":{"path":fixtures.endpoint}}).to_string()
    );
    for fixture in fixtures.serialize_cases {
        let result = serialize_json(&fixture.request_json, &fixture.dialect.to_string());
        match (fixture.wire_json, fixture.error) {
            (Some(wire), None) => assert_eq!(result, format!("{{\"value\":{wire}}}"), "{}", fixture.name),
            (None, Some(error)) => {
                let result: Value = serde_json::from_str(&result)?;
                assert_eq!(result.get("error"), Some(&error), "{}", fixture.name);
            }
            _ => return Err(format!("missing expected result: {}", fixture.name).into()),
        }
    }
    Ok(())
}

// Raw JSON is needed for chunks carrying isolated UTF-16 code units.
#[derive(Deserialize)]
struct Reply<T> {
    value: T,
}

#[derive(Deserialize)]
struct Frame {
    chunks: Vec<Box<serde_json::value::RawValue>>,
    error: Option<Value>,
    #[serde(default, rename = "nanInputTokens")]
    nan_input_tokens: bool,
}

#[test]
fn stream_chunks_and_errors_match_the_archived_translator() -> Result<(), Box<dyn Error>> {
    for fixture in fixtures()?.stream_cases {
        let options = fixture.options.unwrap_or_else(|| json!({})).to_string();
        let mut translator = BindingTranslator::new("Fixture".into(), &options);
        let mut chunks = Vec::new();
        let mut error = None;
        for data in fixture.frames {
            let frame: Reply<Frame> = serde_json::from_str(&translator.push(data))?;
            chunks.extend(frame.value.chunks);
            if frame.value.error.is_some() {
                error = frame.value.error;
                break;
            }
        }
        if error.is_none() {
            #[derive(Deserialize)]
            struct Finish {
                value: Option<Frame>,
                error: Option<Value>,
            }
            let finish: Finish = serde_json::from_str(&translator.finish())?;
            if let Some(value) = finish.value {
                assert_eq!(value.nan_input_tokens, fixture.non_finite.is_some(), "{}", fixture.name);
                chunks.extend(value.chunks);
            }
            error = finish.error;
        }
        let actual = chunks.iter().map(|chunk| chunk.get()).collect::<Vec<_>>().join(",");
        let actual = if fixture.non_finite.is_some() {
            assert!(actual.contains(r#""cacheReadTokens":1e+400"#));
            assert!(actual.contains(r#""outputTokens":-1e+400"#));
            assert!(actual.contains(r#""totalTokens":1e+400"#));
            actual.replace("-1e+400", "null").replace("1e+400", "null")
        } else {
            actual
        };
        assert_eq!(format!("[{actual}]"), fixture.chunks_json, "{}", fixture.name);
        assert_eq!(error, fixture.error, "{}", fixture.name);
    }
    Ok(())
}

#[test]
fn error_operations_match_the_archived_typescript() -> Result<(), Box<dyn Error>> {
    for fixture in fixtures()?.error_cases {
        let (operation, input) = match (fixture.operation.as_str(), fixture.args.as_slice()) {
            ("classification", [status, detail]) => ("errorCode", json!({"status":status.to_string(),"detail":detail})),
            ("moderation", [text]) => ("contentFiltered", text.clone()),
            ("parse", [raw]) => ("parseError", raw.clone()),
            ("inline", [body, display_name]) => ("streamError", json!({"body":body,"displayName":display_name})),
            ("http", [failure]) => {
                let mut failure = failure.clone();
                if let Some(fields) = failure.as_object_mut()
                    && fields.remove("url").is_some()
                {
                    fields.insert("origin".into(), json!("https://host"));
                }
                ("httpError", failure)
            }
            _ => return Err(format!("unknown error fixture: {}", fixture.operation).into()),
        };
        let result: Reply<Value> = serde_json::from_str(&operation_json(operation, &input.to_string()))?;
        assert_eq!(result.value, fixture.value, "{operation}: {input}");
    }
    Ok(())
}
