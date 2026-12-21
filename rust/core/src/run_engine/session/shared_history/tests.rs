use super::{Fault, JsonHistory, JsonSession, RunEvents, WireFault};
use serde_json::{Value, json};

#[test]
fn published_views_preserve_compact_admission_until_rows_are_requested() -> Result<(), WireFault> {
    let history = JsonHistory::new("{}")?;
    let call = concat!(
        r#"{"seq":1,"surfaceOp":"append","event":{"kind":"tool-call","#,
        r#""callId":"c","name":"read","rawArguments":"{}"}}"#
    );
    let row = concat!(
        r#"{"seq":2,"surfaceOp":"append","event":{"kind":"user","message":{"#,
        r#""id":"a","role":"user","source":{"kind":"user"},"content":[{"type":"text","text":"hi"}]}}}"#
    );
    assert!(history.capture_entry(call, 0, 0)? > 0.0);
    assert_eq!(history.generation()?, 0);
    assert_eq!(history.view(r#"{"after":1,"surface":false}"#)?, r#"{"rows":[]}"#);
    assert!(history.capture_entry(row, 0, 1)? > 0.0);
    let request = r#"{"after":2,"surface":true}"#;
    let view = history.view(request)?;
    assert_eq!(view, r#"{"rows":[],"surface":[2]}"#);
    assert!(history.journal()?.published_prefix(2).is_some());
    assert!(history.view(r#"{"after":1,"surface":true}"#)?.contains("hi"));
    assert_eq!(history.view(request)?, view);
    Ok(())
}

fn session() -> Result<JsonSession, WireFault> {
    JsonSession::new(concat!(
        r#"{"provider":"offline","model":"fixture","maxParallel":1,"#,
        r#""tools":[],"hooks":{"beforeStep":true}}"#,
    ))
}

fn append(history: &mut JsonHistory, id: &str) -> Result<(), WireFault> {
    let packet = json!([{
        "event": {
            "kind": "user",
            "message": {
                "id": id,
                "source": { "kind": "user" },
                "role": "user",
                "content": [{ "type": "text", "text": id }]
            }
        }
    }]);
    let output: Value = serde_json::from_str(&history.append(&packet.to_string())?).map_err(WireFault::Output)?;
    assert_eq!(output.get("op").and_then(Value::as_str), Some("emit"));
    assert_eq!(output.get("key").and_then(Value::as_str), Some("accept"));
    assert_eq!(
        output.pointer("/args/0").and_then(Value::as_array).map(Vec::len),
        Some(1)
    );
    Ok(())
}

#[test]
fn the_same_history_can_be_written_while_a_turn_waits_for_a_callback() -> Result<(), WireFault> {
    let mut session = session()?;
    let mut history = JsonHistory::new("{}")?;
    let mut other = JsonHistory::new("{}")?;
    let events = RunEvents::new(100.0, 100_000.0).map_err(WireFault::Run)?;
    append(&mut history, "first")?;
    let stamp = json!({"at": "2026-12-11T00:00:00.000Z", "monotonicMs": 10});
    let start = json!({
        "runId": "run",
        "traceId": "1234567890abcdef1234567890abcdef",
        "spanId": "1234567890abcdef",
        "stamp": stamp,
    });
    let publication: Value = serde_json::from_str(&session.start_turn(&mut history, &start.to_string(), &events)?)
        .map_err(WireFault::Output)?;
    let id = publication.pointer("/step/effects/0/id").and_then(Value::as_u64);
    let id = id.ok_or(WireFault::Run(Fault::CompletionKind))?;
    append(&mut history, "during-hook")?;
    let resume = json!({
        "replies": [{"kind":"stepDecision","id":id}],
        "stamp": stamp,
    });
    assert!(matches!(
        session.resume_with_history(&mut other, &resume.to_string()),
        Err(WireFault::Run(Fault::CompletionOrder))
    ));
    let resumed = session.resume_with_history(&mut history, &resume.to_string())?;
    let resumed: Value = serde_json::from_str(&resumed).map_err(WireFault::Output)?;
    assert_eq!(
        resumed
            .pointer("/step/effects/0/messages/1/content/0/text")
            .and_then(Value::as_str),
        Some("during-hook"),
    );
    assert_eq!(history.generation()?, 0);
    Ok(())
}
