use super::Pipeline;
use crate::run_engine::JsonSession;
use serde_json::{Value, json};

type Error = Box<dyn std::error::Error>;
const TRACE: &str = "0123456789abcdef0123456789abcdef";
const AT: &str = "2026-12-28T00:00:00.000Z";

fn observations(session: &mut JsonSession, queue: &mut Pipeline, actions: &[Value]) -> Result<Value, Error> {
    let mut spans = Vec::new();
    let mut captures = Vec::new();
    for action in actions {
        let handle = action.get("handle");
        match action.get("kind").and_then(Value::as_str) {
            Some("open") => {
                let id = handle.and_then(Value::as_u64).ok_or("missing handle")? + 1;
                let span = format!("{id:016x}");
                spans.push(json!({"kind":"open","handle":handle,
                    "correlation":{"traceId":TRACE,"spanId":span,"runId":"run",
                    "parentSpanId":action.pointer("/input/parent/spanId")},
                    "traceparent":format!("00-{TRACE}-{span}-01")}));
            }
            Some("end") => spans.push(json!({"kind":"end","handle":handle})),
            Some("capture") => {
                assert_eq!(action.pointer("/event/ticket"), Some(&json!(true)));
                assert!(action.pointer("/event/data").is_none());
                let id = action.pointer("/event/eventId").ok_or("missing event")?;
                let packet = json!({"id":id,"ids":["exporter"]});
                let admission: Value = serde_json::from_str(&session.capture_bus(queue, &packet.to_string())?)?;
                assert_eq!(admission.pointer("/receipt/status"), Some(&json!("accepted")));
                captures.push(json!({"kind":"capture","eventId":id,"receipt":admission.get("receipt")}));
            }
            _ => return Err("unknown action".into()),
        }
    }
    Ok(json!({"spans":spans,"captures":captures}))
}

#[test]
fn session_turn_to_export_batch() -> Result<(), Error> {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}"#)?;
    let mut queue = Pipeline::new(100., 1_000_000., 50., 100_000.)?;
    let stamp = json!({"at":AT,"monotonicMs":1});
    let input = json!({"runId":"run","traceId":TRACE,"input":"hello","stamp":stamp,
        "observation":{"agentId":"agent","conversationId":"conversation","resident":true,
        "observer":{"mode":"operational","resource":{"sdkName":"ai-agent-sdk","sdkVersion":"test","runtime":"edge"}}}});
    let mut packet: Value = serde_json::from_str(&session.start(&input.to_string())?)?;
    for _ in 0..32 {
        if packet.get("response").is_some() {
            break;
        }
        let next = if let Some(actions) = packet.get("observations").and_then(Value::as_array) {
            let replies = observations(&mut session, &mut queue, actions)?;
            json!({"replies":[],"observation":replies,"stamp":stamp})
        } else {
            let id = packet.pointer("/step/effects/0/id").ok_or("missing model")?;
            let chunks = json!([{"type":"block-end","index":0,"block":{"type":"text","text":"answer"}},
                {"type":"finish","reason":{"kind":"stop"}}]);
            json!({"replies":[{"kind":"model","id":id,"chunks":chunks,"eof":true}],
                "providerSequence":packet.pointer("/providerScope/lease"),"stamp":stamp})
        };
        packet = serde_json::from_str(&session.resume(&next.to_string())?)?;
    }
    assert!(packet.get("response").is_some(), "{packet}");
    let ids = queue.command("ids", Value::Null)?;
    let keys = queue.command("select", json!([ids, "exporter"]))?;
    let batch = queue.command("batch", json!({"keys":keys,"id":"batch","at":AT}))?;
    let events = batch.get("events").and_then(Value::as_array).ok_or("missing batch")?;
    let names: Vec<_> = events.iter().filter_map(|event| event.get("name")?.as_str()).collect();
    assert_eq!(names.first(), Some(&"sdk.agent.run"));
    assert!(names.contains(&"sdk.agent.turn"));
    assert_eq!(names.last(), Some(&"sdk.agent.run"));
    assert_eq!(events.last().and_then(|event| event.get("phase")), Some(&json!("end")));
    queue.command("ack", json!({"keys":keys,"id":"exporter","at":AT}))?;
    assert_eq!(queue.health()?.get("exported"), Some(&json!(events.len())));
    Ok(())
}

fn first_wave(queue: &mut Pipeline) -> Result<(JsonSession, Value), Error> {
    let mut session = JsonSession::new(r#"{"provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[]}"#)?;
    let stamp = json!({"at":AT,"monotonicMs":1});
    let input = json!({"runId":"run","traceId":TRACE,"input":"hello","stamp":stamp,
        "observation":{"agentId":"agent","conversationId":"conversation","resident":true,
        "observer":{"mode":"operational","resource":{"sdkName":"ai-agent-sdk","sdkVersion":"test","runtime":"edge"}}}});
    let start: Value = serde_json::from_str(&session.start(&input.to_string())?)?;
    let actions = start
        .get("observations")
        .and_then(Value::as_array)
        .ok_or("missing open")?;
    let replies = observations(&mut session, queue, actions)?;
    let next = json!({"replies":[],"observation":replies,"stamp":stamp});
    let packet: Value = serde_json::from_str(&session.resume(&next.to_string())?)?;
    let id = packet
        .pointer("/observations/0/event/eventId")
        .ok_or("missing ticket")?;
    Ok((session, json!({"id":id,"ids":["exporter"]})))
}

#[test]
fn replay_and_wrong_ticket_do_not_consume_a_record() -> Result<(), Error> {
    let mut queue = Pipeline::new(100., 1_000_000., 50., 100_000.)?;
    let (mut session, ticket) = first_wave(&mut queue)?;
    let packet = ticket.to_string();
    assert!(session.capture_bus(&mut queue, r#"{"id":"other"}"#).is_err());
    session.capture_bus(&mut queue, &packet)?;
    assert!(session.capture_bus(&mut queue, &packet).is_err());
    assert_eq!(queue.health()?.get("accepted"), Some(&json!(1)));
    Ok(())
}

#[test]
fn dropping_a_wave_does_not_publish_or_retain_a_queue_entry() -> Result<(), Error> {
    let mut queue = Pipeline::new(100., 1_000_000., 50., 100_000.)?;
    let (session, _) = first_wave(&mut queue)?;
    drop(session);
    assert_eq!(queue.command("ids", Value::Null)?, json!([]));
    assert_eq!(queue.health()?.get("accepted"), Some(&json!(0)));
    Ok(())
}

#[test]
fn failed_callback_discards_the_unread_ticket_on_resume() -> Result<(), Error> {
    let mut queue = Pipeline::new(100., 1_000_000., 50., 100_000.)?;
    let (mut session, ticket) = first_wave(&mut queue)?;
    let rejected = json!({"kind":"capture-failed","eventId":ticket.get("id"),
        "error":{"type":"Error","message":"callback failed"}});
    let next = json!({"replies":[],"observation":{"spans":[],"captures":[rejected]},
        "stamp":{"at":AT,"monotonicMs":1}});
    session.resume(&next.to_string())?;
    assert!(session.capture_bus(&mut queue, &ticket.to_string()).is_err());
    assert_eq!(queue.command("ids", Value::Null)?, json!([]));
    Ok(())
}
