//! Standalone protocol calls share the recorded TypeScript request and event streams.
use ai_agent_sdk::wire::{ProtocolDefinition, ProtocolRequest, ProtocolSseEvent, anthropic, chat, gemini, responses};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::time::{Duration, SystemTime};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Recording {
    request: ProtocolRequest,
    responses: Case,
    chat: Case,
    anthropic: Case,
    gemini: Case,
    failures: Value,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    path: String,
    headers: Value,
    dialect: Value,
    body: Value,
    events: Vec<ProtocolSseEvent>,
    chunks: Value,
}

fn fixture() -> serde_json::Result<Recording> {
    serde_json::from_str(include_str!("offline_codecs.json"))
}

fn compare<E: DeserializeOwned>(codec: &impl ProtocolDefinition, case: Case, input: &ProtocolRequest) -> Result {
    assert_eq!(codec.id(), case.id);
    assert_eq!(codec.endpoint_path(), case.path);
    assert_eq!(json!(codec.protocol_headers()), case.headers);
    assert_eq!(codec.dialect(), case.dialect);
    assert_eq!(json!(codec.serialize(input)?), case.body);
    assert_eq!(serde_json::from_str::<Value>(&codec.serialize_body(input)?)?, case.body);
    let mut stream = codec.translate(input, "Fixture");
    let mut chunks = Vec::new();
    for frame in case.events {
        if frame.data != "[DONE]" {
            let _: E = serde_json::from_str(&frame.data)?;
        }
        for row in stream.push(frame) {
            chunks.push(row?);
        }
    }
    for row in stream.finish() {
        chunks.push(row?);
    }
    assert_eq!(json!(chunks), case.chunks);
    Ok(())
}

#[test]
fn recorded_protocols_without_http() -> Result {
    let report = fixture()?;
    let input = &report.request;
    let model = input.model()?.ok_or("missing model metadata")?;
    assert_eq!(model.model.name, "Fixture");
    let copy = ProtocolRequest::new(input.options.clone())
        .with_max_tokens(300)
        .with_model(&model);
    assert_eq!(json!(copy), json!(input));
    let mut completions = chat::ChatCompletionsProtocolDefinition::default();
    completions.options.think_tags = Some(false);
    compare::<responses::WireStreamEvent>(
        &responses::ResponsesProtocolDefinition::default(),
        report.responses,
        input,
    )?;
    compare::<chat::WireStreamChunk>(&completions, report.chat, input)?;
    compare::<anthropic::WireStreamEvent>(
        &anthropic::AnthropicMessagesProtocolDefinition::default(),
        report.anthropic,
        input,
    )?;
    compare::<gemini::WireStreamEvent>(
        &gemini::GeminiInteractionsProtocolDefinition::default(),
        report.gemini,
        input,
    )
}

#[test]
fn chat_failure_helpers() -> Result {
    let expected = fixture()?.failures;
    let body = r#"{"error":{"message":"slow down","type":"limit","description":"retry"}}"#;
    let failure = chat::ChatCompletionsHttpFailure {
        status: 429,
        display_name: "Fixture".into(),
        url: None,
        headers: [
            ("Retry-After".into(), "12".into()),
            ("X-Request-Id".into(), "trace".into()),
        ]
        .into(),
        body: body.into(),
    };
    let now = SystemTime::UNIX_EPOCH;
    let http = chat::http_error(&failure, now)?;
    let stream = chat::stream_error(&serde_json::from_str(r#"{"message":"bad","code":"input"}"#)?, "Fixture");
    let transport = chat::transport_error("Error", Some("connection"), "fallback");
    assert_eq!(http.status, 429);
    assert_eq!(http.request_id.as_deref(), Some("trace"));
    assert_eq!(http.provider_retry_after_ms, Some(12000.0));
    assert_eq!(
        chat::retry_after("Thu, 01 Jan 1970 00:00:12 GMT", now),
        Some(Duration::from_secs(12))
    );
    let actual = json!({
        "parsed": chat::parse_body(body),
        "code":chat::error_code(429,""),
        "retry":chat::retry_after("12",now).map(|time| time.as_millis()),
        "requestId":chat::request_id(&failure.headers),
        "filtered":chat::is_content_filtered("content_policy_violation"),
        "answer":chat::json_answer_from_reasoning(r#"{"ok":true}"#),
        "errors":[[http.code,http.message],[stream.code,stream.message],[transport.code,transport.message]],
    });
    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn deep_replay_stays_in_the_encoded_body() -> Result {
    let mut request = fixture()?.request;
    let call = request
        .options
        .messages
        .iter_mut()
        .flat_map(|row| &mut row.content)
        .find(|part| part.kind == "tool-call")
        .ok_or("missing tool call")?;
    let arguments = format!(r#"{{"deep":{}42{}}}"#, "[".repeat(192), "]".repeat(192));
    call.fields.insert("arguments".into(), json!(arguments));
    let messages = anthropic::AnthropicMessagesProtocolDefinition::default();
    let interactions = gemini::GeminiInteractionsProtocolDefinition::default();
    assert!(messages.serialize_body(&request)?.contains(&arguments));
    assert!(interactions.serialize_body(&request)?.contains(&arguments));
    Ok(())
}

#[test]
fn two_streams_do_not_share_parser_state() -> Result {
    let case = fixture()?;
    let mut chat = chat::ChatCompletionsProtocolDefinition::default();
    chat.options.path = Some("/custom".into());
    chat.provider.developer_role = true;
    assert_eq!(chat.endpoint_path(), "/custom");
    assert_eq!(chat.dialect().get("systemRole"), Some(&json!("developer")));
    let mut abandoned = chat.translate(&case.request, "Fixture");
    let mut next = chat.translate(&case.request, "Fixture");
    let first = case.chat.events.first().ok_or("missing event")?;
    let rows = abandoned.push(first.clone());
    assert!(!rows.is_empty());
    drop(abandoned);
    let mut rows = Vec::new();
    for event in case.chat.events {
        rows.extend(next.push(event));
    }
    rows.extend(next.finish());
    assert_eq!(
        json!(rows.into_iter().collect::<std::result::Result<Vec<_>, _>>()?),
        case.chat.chunks
    );
    Ok(())
}

fn round_trip<T: DeserializeOwned + serde::Serialize>(wire: Value) -> Result {
    let parsed: T = serde_json::from_value(wire.clone())?;
    assert_eq!(serde_json::to_value(parsed)?, wire);
    Ok(())
}

#[test]
fn responses_records_and_overrides() -> Result {
    use responses::*;
    let mut codec = ResponsesProtocolDefinition::default();
    codec.provider.store = true;
    codec.provider.prompt_cache_key = Some("cache".into());
    codec.options.max_output_tokens = Some(false);
    let body = codec.serialize(&fixture()?.request)?;
    assert_eq!(body.store, Some(true));
    assert_eq!(body.prompt_cache_key.as_deref(), Some("cache"));
    assert_eq!(body.max_output_tokens, None);
    round_trip::<ResponsesReasoningState>(json!({"encryptedContent":"x","summary":["y"]}))?;
    round_trip::<WireInputItem>(
        json!({"type":"reasoning","summary":[{"type":"summary_text","text":"ok"}],
        "content":[{"type":"reasoning_text","text":"text"}],"encrypted_content":"x"}),
    )?;
    round_trip::<WireContentPart>(json!({"type":"output_text","text":"hi","annotations":[
        {"type":"url_citation","url":"https://example.invalid","start_index":0}]}))?;
    round_trip::<WireContentPart>(json!({"type":"input_image","file_id":"f","detail":"original"}))?;
    round_trip::<WireTool>(json!({"type":"function","name":"add","description":"sum","strict":true,"parameters":{}}))?;
    round_trip::<WireTool>(json!({"type":"web_search","filters":{"allowed_domains":["example.invalid"]}}))?;
    round_trip::<WireToolChoice>(json!({"type":"function","name":"add"}))?;
    round_trip::<WireTextControls>(json!({"format":{"type":"json_schema","name":"sum","schema":{},"strict":true}}))?;
    round_trip::<WireResponse>(json!({"usage":{"input_tokens_details":{"cached_tokens":4},
        "output_tokens_details":{"reasoning_tokens":2}},"incomplete_details":{"reason":"max_output_tokens"},
        "error":{"type":"rate_limit","code":"busy","message":"retry"}}))?;
    round_trip::<WireOutputItem>(json!({"id":"item","type":"function_call","name":"add","arguments":"{}"}))
}

#[test]
fn chat_records_and_overrides() -> Result {
    use chat::*;
    round_trip::<ChatCompletionsReasoningState>(json!({"field":"think-tag"}))?;
    round_trip::<WireContentPart>(
        json!({"type":"image_url","image_url":{"url":"data:image/png;base64,AQID",
        "detail":"low"}}),
    )?;
    round_trip::<WireStreamChunk>(json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,
        "function":{"name":"ask","arguments":"{"}}]}}]}))?;
    round_trip::<WireResponse>(json!({"choices":[{"message":{"role":"assistant","content":"ok"},
        "finish_reason":"stop"}],"usage":{"prompt_tokens_details":{"cached_tokens":12},
        "completion_tokens_details":{"reasoning_tokens":6}}}))?;
    round_trip::<WireTool>(json!({"type":"function","function":{"name":"ask","parameters":{}}}))?;
    round_trip::<WireToolChoice>(json!({"type":"function","function":{"name":"ask"}}))?;
    round_trip::<WireResponseFormat>(
        json!({"type":"json_schema","json_schema":{"name":"a","schema":{},"strict":true}}),
    )?;
    round_trip::<WireErrorResponse>(
        json!({"error":{"type":"limit","description":"retry","code":1,"message":"later",
        "detail":"throttle","param":"prompt"}}),
    )?;
    let mut decoder = ai_agent_sdk::wire::Decoder::chat(
        "Fixture",
        ChatCompletionsTranslateOptions {
            json_output: Some(false),
            model: Some("test".into()),
            think_tags: Some(true),
        },
    );
    let event = fixture()?.chat.events.into_iter().next().ok_or("no chat event")?;
    assert!(decoder.push(event).into_iter().all(|row| row.is_ok()));
    Ok(())
}

#[test]
fn messages_records_and_overrides() -> Result {
    use anthropic::*;
    let mut codec = AnthropicMessagesProtocolDefinition::default();
    codec.provider.beta = vec!["example".into()];
    codec.provider.prompt_caching = true;
    codec.options.budgets = Some(ThinkingBudgets::from_iter(
        DEFAULT_THINKING_BUDGETS.map(|(k, v)| (k.into(), v)),
    ));
    assert_eq!(
        codec.protocol_headers().get("anthropic-beta").map(String::as_str),
        Some("example")
    );
    let mut decoder = AnthropicTranslateOptions::default().translate("Fixture");
    let event = fixture()?
        .anthropic
        .events
        .into_iter()
        .next()
        .ok_or("no messages event")?;
    assert!(decoder.push(event).into_iter().all(|row| row.is_ok()));
    round_trip::<AnthropicReasoningState>(json!({"kind":"thinking","signature":"x"}))?;
    round_trip::<WireToolResultContent>(
        json!({"type":"image","source":{"type":"url","url":"https://example.invalid"}}),
    )?;
    round_trip::<WireRequestBlock>(json!({"type":"document","source":{"type":"file","file_id":"doc"},
        "citations":{"enabled":true}}))?;
    round_trip::<WireDelta>(json!({"type":"citations_delta","citation":{"type":"char_location","start":0}}))?;
    round_trip::<WireServerToolUseBlock>(json!({"type":"server_tool_use","id":"a","name":"search","input":{}}))?;
    round_trip::<WireWebSearchToolResultBlock>(
        json!({"type":"web_search_tool_result","tool_use_id":"a","content":[]}),
    )?;
    round_trip::<WireTool>(json!({"name":"ask","description":"ask","input_schema":{}}))?;
    round_trip::<WireTool>(json!({"type":"web_search_20250305","name":"web_search","max_uses":3}))?;
    round_trip::<WireSystemBlock>(json!({"type":"text","text":"ask","cache_control":{"type":"ephemeral","ttl":"5m"}}))?;
    round_trip::<WireToolChoice>(json!({"type":"tool","name":"ask"}))?;
    round_trip::<WireThinking>(json!({"type":"enabled","budget_tokens":2048}))?;
    round_trip::<WireOutputConfig>(json!({"effort":"high","format":{"type":"json_schema","schema":{}}}))?;
    round_trip::<WireErrorResponse>(json!({"type":"error","error":{"message":"overloaded"}}))
}

#[test]
fn interactions_records_and_overrides() -> Result {
    use gemini::*;
    let mut codec = GeminiInteractionsProtocolDefinition::default();
    codec.options.store = true;
    codec.options.disable_summaries = true;
    assert_eq!(codec.dialect().get("thinkingSummaries"), Some(&json!("none")));
    assert!(codec.serialize(&fixture()?.request)?.store);
    round_trip::<WireTextContent>(json!({"type":"text","text":"abc","annotations":[{"type":"citation","title":"A"}]}))?;
    round_trip::<WireImageContent>(json!({"type":"image","uri":"gs://image","resolution":"high"}))?;
    round_trip::<WireDocumentContent>(json!({"type":"document","uri":"gs://doc"}))?;
    round_trip::<GeminiThoughtState>(json!({"signature":"x","summary":[{"type":"text","text":"summary"}]}))?;
    round_trip::<WireTool>(json!({"type":"function","name":"ask","description":"ask","parameters":{}}))?;
    round_trip::<WireTool>(json!({"type":"google_search","search_types":["web_search"]}))?;
    round_trip::<WireGenerationConfig>(json!({"max_output_tokens":420,"temperature":0.5,"top_p":0.9,
        "stop_sequences":["."],"thinking_level":"low","thinking_summaries":"auto",
        "tool_choice":{"allowed_tools":{"mode":"any","tools":["ask"]}}}))?;
    round_trip::<WireResponseFormat>(json!({"type":"text","mime_type":"application/json","schema":{}}))?;
    round_trip::<WireStreamEvent>(json!({"event_type":"error","error":{"message":"busy"}}))
}
