use super::{ResponsesError, ResponsesStream, replay_content, replay_summary};

#[test]
fn first_seen_flush_and_terminal_tool_signal() -> Result<(), ResponsesError> {
    let mut stream = ResponsesStream::new(true);
    assert_eq!(stream.open(1)?, 0);
    assert_eq!(stream.complete(), 2);
    assert_eq!(stream.open(2)?, 1);
    assert_eq!(stream.complete(), 1);
    assert_eq!(stream.recover_text()?, 2);
    assert_eq!(stream.open(4), Err(ResponsesError::InvalidItemKind));
    assert_eq!(stream.open(0)?, 3);
    Ok(())
}

#[test]
fn summary_and_content_handle_omitted_part_keys_differently() -> Result<(), ResponsesError> {
    let mut stream = ResponsesStream::new(false);
    let item = stream.open(1)?;
    assert!(!stream.reasoning_delta(item, 13)?);
    assert!(!stream.reasoning_delta(item, 1)?);
    assert!(!stream.reasoning_delta(item, 13)?);
    assert!(stream.reasoning_delta(item, 13)?);
    assert!(!stream.reasoning_delta(item, 14)?);
    assert!(!stream.reasoning_delta(item, 2)?);
    assert!(stream.reasoning_delta(item, 14)?);
    assert_eq!(stream.reasoning_done(item, 2)?, 2);
    assert_eq!(stream.reasoning_done(item, 7)?, 5);
    Ok(())
}

#[test]
fn request_replay_does_not_relabel_stored_raw_content() {
    assert_eq!(replay_content(8 | 2), 0);
    assert_eq!(replay_content(8 | 2 | 1), 1);
    assert_eq!(replay_content(1), 2);
    assert_eq!(replay_summary(1 | 2 | 4), 1);
    assert_eq!(replay_summary(4), 0);
    assert_eq!(replay_summary(0), 2);
}

#[test]
fn preserves_split_utf16_surrogates_when_accumulating_reasoning() -> Result<(), super::WireError> {
    use super::{Translator, stringify};
    use crate::http::SseEvent;

    let mut translator = Translator::new("Fixture", None);
    let mut push = |data: &str| {
        translator.push(SseEvent {
            event: None,
            data: data.into(),
        })
    };
    push(r#"{"type":"response.output_item.added","item":{"type":"reasoning","id":"r\ud800"}}"#)?;
    let first = push(r#"{"type":"response.reasoning_text.delta","item_id":"r\ud800","delta":"\ud83d"}"#)?;
    assert_eq!(
        stringify(&serde_json::Value::Array(first)),
        r#"[{"type":"reasoning-delta","index":0,"text":"\ud83d","kind":"content"}]"#
    );
    push(r#"{"type":"response.reasoning_text.delta","item_id":"r\ud800","delta":"\udc36"}"#)?;
    let done = push(r#"{"type":"response.output_item.done","item":{"type":"reasoning","id":"r\ud800"}}"#)?;
    assert_eq!(
        stringify(&serde_json::Value::Array(done)),
        concat!(
            r#"[{"type":"block-end","index":0,"block":{"type":"reasoning","text":"\ud83d\udc36","#,
            r#""kind":"content","providerState":{"id":"r\ud800"}}}]"#,
        )
    );
    Ok(())
}

#[test]
fn serializes_tagged_byte_arrays_as_existing_base64_media() -> Result<(), Box<dyn std::error::Error>> {
    use super::{default_dialect, serialize, stringify};
    use crate::model::ProtocolRequest;

    let request: ProtocolRequest = serde_json::from_str(concat!(
        r#"{"options":{"model":"fixture","messages":[{"role":"user","content":[{"type":"image","#,
        r#""source":{"kind":"base64","mediaType":"image/png","data":{"$bytes":"AQID"}}}]}]}}"#,
    ))?;
    assert!(stringify(&serialize(&request, &default_dialect())?).contains("data:image/png;base64,AQID"));
    Ok(())
}

#[test]
fn malformed_json_reports_the_original_parser_location() {
    use super::Translator;
    use crate::http::SseEvent;

    for (data, message) in [
        (
            r#"{"a":1,"#,
            "Expected double-quoted property name in JSON at position 7 (line 1 column 8)",
        ),
        (
            r#"{"a":"\u123x"}"#,
            "Bad Unicode escape in JSON at position 11 (line 1 column 12)",
        ),
        (
            "{\"a\":\"a\nb\"}",
            "Bad control character in string literal in JSON at position 7 (line 1 column 8)",
        ),
    ] {
        let mut translator = Translator::new("Fixture", None);
        let cause = translator
            .push(SseEvent {
                event: None,
                data: data.into(),
            })
            .err()
            .and_then(|error| error.cause);
        assert_eq!(cause.as_ref().map(|cause| cause.name.as_str()), Some("SyntaxError"));
        assert_eq!(cause.as_ref().map(|cause| cause.message.as_str()), Some(message));
    }
}
