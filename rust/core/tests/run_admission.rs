use ai_agent_sdk_core::run_engine::{JsonSession, RunEvents};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn start(input: Value) -> TestResult<(Value, RunEvents)> {
    let at = "2026-01-01T00:00:00Z";
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[],"initializedAt":at
        })
        .to_string(),
    )?;
    let events = RunEvents::new(100.0, 100_000.0)?;
    let request = json!({
        "input":input,"runId":"run","traceId":"0123456789abcdef0123456789abcdef",
        "spanId":"0123456789abcdef","stamp":{"at":at,"monotonicMs":1},
        "requestLimit":{"bytes":1,"standard":2,"process":2,"finalAnswer":2,"forcedFinal":2}
    });
    let response = session.start_stream(&request.to_string(), &events)?;
    Ok((serde_json::from_str(&response)?, events))
}

#[test]
fn malformed_user_message_never_opens_the_run() -> TestResult {
    let (response, events) = start(json!({"role":"user","content":5}))?;
    assert_eq!(
        response.pointer("/response/report/errors/0/code"),
        Some(&json!("OPERATION_FAILED"))
    );
    assert_eq!(
        response.pointer("/response/report/operationCounts/turn/total"),
        Some(&json!(0))
    );
    assert_eq!(
        response.pointer("/failure/message"),
        Some(&json!("history entry 1 user.message.id must be a non-empty string"))
    );
    assert_eq!(events.take()?, "null");
    Ok(())
}

#[test]
fn oversized_request_closes_its_chat_span_with_an_error() -> TestResult {
    let (response, events) = start(json!("question"))?;
    let batch: Vec<Value> = serde_json::from_str(&events.take()?)?;
    let chat = batch
        .iter()
        .find(|event| event.get("kind") == Some(&json!("chat")))
        .ok_or("missing chat span")?;
    assert_eq!(chat.get("type"), Some(&json!("span-start")));
    let end = batch
        .iter()
        .find(|event| event.get("type") == Some(&json!("span-end")) && event.get("trace") == chat.get("trace"))
        .ok_or("missing chat end")?;
    assert_eq!(end.get("status"), Some(&json!("error")));
    assert!(end.get("error").is_some());
    assert_eq!(
        response.pointer("/response/outcome/reason/failure/code"),
        Some(&json!("MODEL_REQUEST_TOO_LARGE"))
    );
    assert_eq!(events.take()?, "null");
    Ok(())
}

fn resume(session: &mut JsonSession, previous: &Value, mut reply: Value) -> TestResult<Value> {
    let id = previous.pointer("/step/effects/0/id").ok_or("missing effect")?;
    reply
        .as_object_mut()
        .ok_or("invalid reply")?
        .insert("id".into(), id.clone());
    let input = json!({"stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":2},"replies":[reply]});
    Ok(serde_json::from_str(&session.resume(&input.to_string())?)?)
}

#[test]
fn strict_image_check_precedes_the_first_turn_event() -> TestResult {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}"#)?;
    let events = RunEvents::new(100.0, 100_000.0)?;
    let input = json!({
        "input":{"id":"question","role":"user","source":{"kind":"user"},
            "content":[{"type":"image","source":{"kind":"file","fileId":"photo"}}]},
        "strictInput":{"image":true},"runId":"run","traceId":"0123456789abcdef0123456789abcdef",
        "spanId":"0123456789abcdef","stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":1}
    });
    let pending: Value = serde_json::from_str(&session.start_stream(&input.to_string(), &events)?)?;
    assert_eq!(
        pending.pointer("/step/effects/0/kind"),
        Some(&json!("resolveModelInput"))
    );
    assert_eq!(events.take()?, "");
    let accepted = resume(
        &mut session,
        &pending,
        json!({
            "kind":"modelInputResolved","model":"gpt-6-luna","modalities":["image"]
        }),
    )?;
    assert_eq!(accepted.pointer("/step/effects/0/kind"), Some(&json!("model")));
    let frames = accepted
        .get("events")
        .and_then(Value::as_array)
        .ok_or("missing events")?;
    assert_eq!(
        frames
            .iter()
            .filter(|event| event.get("type") == Some(&json!("turn-start")))
            .count(),
        1
    );
    Ok(())
}

fn pending_commit() -> TestResult<(JsonSession, Value)> {
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":2,"tools":[],
            "initializedAt":"2026-01-01T00:00:00Z",
            "memory":{"autoCaptureObjective":false,"maxInjectedChars":256,"maxItems":5,
                      "maxItemChars":100,"maxStoredChars":1000}
        })
        .to_string(),
    )?;
    let input = json!({
        "input":"question","runId":"run","traceId":"0123456789abcdef0123456789abcdef",
        "stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":1},
        "memoryBinding":{"agentId":"agent","conversationId":"conversation",
            "config":{"bindingId":"store","requirement":"required","scope":{"kind":"fixed","key":"test"}}}
    });
    let load: Value = serde_json::from_str(&session.start(&input.to_string())?)?;
    assert_eq!(load.pointer("/step/effects/0/bindingId"), Some(&json!("store")));
    let model = resume(
        &mut session,
        &load,
        json!({"kind":"memoryStoreLoaded","result":{"status":"not-found"}}),
    )?;
    let commit = resume(
        &mut session,
        &model,
        json!({
            "kind":"model","eof":true,"chunks":[
                {"type":"block-end","index":0,"block":{"type":"text","text":"answer"}},
                {"type":"finish","reason":{"kind":"stop"}}
            ]
        }),
    )?;
    assert_eq!(commit.pointer("/step/effects/0/action"), Some(&json!("commit")));
    assert_eq!(commit.pointer("/step/effects/0/bindingId"), Some(&json!("store")));
    assert!(commit.get("response").is_none());
    Ok((session, commit))
}

#[test]
fn memory_load_and_commit_use_the_same_binding() -> TestResult {
    let (mut session, commit) = pending_commit()?;
    let done = resume(
        &mut session,
        &commit,
        json!({"kind":"memoryStoreSaved","result":{"status":"committed","revision":"1"}}),
    )?;
    assert_eq!(done.pointer("/response/text"), Some(&json!("answer")));
    assert_eq!(
        done.pointer("/response/report/operationCounts/memory/success"),
        Some(&json!(3))
    );
    assert_eq!(
        done.pointer("/response/report/operationCounts/turn/success"),
        Some(&json!(1))
    );
    Ok(())
}

#[test]
fn history_limits_distinguish_row_size_from_capacity() {
    use ai_agent_sdk_core::run_engine::Fault;
    for (fault, expected) in [
        (Fault::HistoryEntries { limit: 3 }, "history reached its 3-entry limit"),
        (Fault::HistoryBytes { limit: 512 }, "history reached its 512-byte limit"),
        (
            Fault::HistoryEntryBytes { limit: 128 },
            "history entry exceeds the 128-byte limit",
        ),
    ] {
        assert_eq!(fault.to_string(), expected);
    }
}

#[test]
fn terminal_recovery_publishes_one_standalone_answer() -> TestResult {
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[],
            "hooks":{"terminalRecovery":true}
        })
        .to_string(),
    )?;
    let events = RunEvents::new(100.0, 100_000.0)?;
    let input = json!({
        "input":"question","runId":"run","traceId":"0123456789abcdef0123456789abcdef",
        "spanId":"0123456789abcdef","stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":1}
    });
    let model: Value = serde_json::from_str(&session.start_stream(&input.to_string(), &events)?)?;
    let recovery = resume(
        &mut session,
        &model,
        json!({
            "kind":"model","eof":true,"chunks":[{"type":"finish","reason":{"kind":"stop"}}]
        }),
    )?;
    assert_eq!(
        recovery.pointer("/step/effects/0/kind"),
        Some(&json!("terminalRecovery"))
    );
    let done = resume(
        &mut session,
        &recovery,
        json!({"kind":"terminalRecovered","formatted":"fallback"}),
    )?;
    assert_eq!(done.pointer("/response/text"), Some(&json!("fallback")));
    let batch: Vec<Value> = serde_json::from_str(&events.take()?)?;
    let answers: Vec<_> = batch
        .iter()
        .filter(|event| {
            event
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind.starts_with("assistant-"))
        })
        .collect();
    let [message, text] = answers.as_slice() else {
        return Err(format!("unexpected assistant events {answers:?}").into());
    };
    assert_eq!(message.get("type"), Some(&json!("assistant-message")));
    assert_eq!(text.get("type"), Some(&json!("assistant-text")));
    assert_eq!(text.get("timing"), Some(&json!("standalone")));
    assert_eq!(text.get("text"), Some(&json!("fallback")));
    assert_eq!(text.get("messageId"), message.pointer("/message/id"));
    Ok(())
}

#[test]
fn required_commit_failure_does_not_reopen_the_finished_turn() -> TestResult {
    let (mut session, commit) = pending_commit()?;
    let done = resume(
        &mut session,
        &commit,
        json!({
            "kind":"memoryStoreSaved","result":{"status":"failed","facts":{
                "callerAborted":false,"operationAborted":false,"dispatched":true
            }}
        }),
    )?;
    let report = done.pointer("/response/report").ok_or("missing report")?;
    assert_eq!(report.get("status"), Some(&json!("error")));
    assert_eq!(report.pointer("/operationCounts/turn/success"), Some(&json!(1)));
    assert_eq!(report.pointer("/operationCounts/memory/error"), Some(&json!(1)));
    assert_eq!(report.pointer("/errors/0/code"), Some(&json!("MEMORY_COMMIT_FAILED")));
    Ok(())
}

fn successful_hooks(sections: Vec<Value>, hooks: usize) -> TestResult<u64> {
    let registrations = vec![json!(["SessionStart", null, false, null, false, null]); hooks];
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[],
            "contextSections":sections,"lifecycle":registrations
        })
        .to_string(),
    )?;
    let input = json!({
        "input":"question","runId":"run","traceId":"0123456789abcdef0123456789abcdef",
        "stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":1}
    });
    let mut input = input;
    if hooks > 0 {
        input
            .as_object_mut()
            .ok_or("invalid start")?
            .insert("lifecycle".into(), json!({"conversationId":"conversation"}));
    }
    let mut step: Value = serde_json::from_str(&session.start(&input.to_string())?)?;
    if hooks > 0 {
        let receipts: Vec<_> = (0..hooks)
            .map(|id| json!({"id":id,"result":{"kind":"returned","output":{}}}))
            .collect();
        assert_eq!(step.pointer("/step/effects/0/kind"), Some(&json!("lifecycleAdmission")));
        step = resume(
            &mut session,
            &step,
            json!({"kind":"lifecycleAdmission","reply":{"receipts":receipts}}),
        )?;
    }
    for _ in sections {
        assert_eq!(step.pointer("/step/effects/0/kind"), Some(&json!("resolveContext")));
        step = resume(
            &mut session,
            &step,
            json!({"kind":"contextResolved","reply":{"kind":"unchanged"}}),
        )?;
    }
    let done = resume(
        &mut session,
        &step,
        json!({
            "kind":"model","eof":true,"chunks":[
                {"type":"block-end","index":0,"block":{"type":"text","text":"answer"}},
                {"type":"finish","reason":{"kind":"stop"}}
            ]
        }),
    )?;
    Ok(done
        .pointer("/response/report/operationCounts/hook/success")
        .and_then(Value::as_u64)
        .ok_or("missing hook count")?)
}

#[test]
fn each_unchanged_context_section_counts_as_one_hook() -> TestResult {
    let base = successful_hooks(vec![], 0)?;
    assert_eq!(
        successful_hooks(vec![json!({"id":"a"}), json!({"id":"b"})], 0)?,
        base + 2
    );
    Ok(())
}

#[test]
fn two_hooks_in_one_session_start_wave_count_separately() -> TestResult {
    assert_eq!(successful_hooks(vec![], 2)?, successful_hooks(vec![], 1)? + 1);
    Ok(())
}
