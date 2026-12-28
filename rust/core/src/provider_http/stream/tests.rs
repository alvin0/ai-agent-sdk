use super::{BridgeTask, Effect, Packet, Stream, Value};
use crate::{io::bridge::SyncEffects, run_engine::AgentRun};
use serde_json::json;

type Error = Box<dyn std::error::Error>;

fn responses() -> Result<BridgeTask, Error> {
    let sync = SyncEffects {
        now: Box::new(|| 1.),
        monotonic: Box::new(|| 1.),
        random: Box::new(|_| Ok(())),
        log: Box::new(|_, _| {}),
    };
    let input = json!({
        "displayName":"Responses", "provider":"offline", "model":"gpt-6-luna",
        "maxRequestBytes":1024, "maxErrorBodyBytes":1024, "limits":{},
        "codec":{"id":"openai-responses"}
    });
    Ok(crate::provider_http::task(&input.to_string(), sync)?)
}

fn opening(task: &mut BridgeTask, chunks: &mut Vec<Value>) -> Result<u32, Error> {
    let mut first = Some(
        [
            frame(json!({"type":"response.output_item.added","item":{"type":"message","id":"i"}})),
            frame(json!({"type":"response.output_text.delta","output_index":0,
        "content_index":0,"item_id":"i","delta":"A"})),
        ]
        .concat(),
    );
    for _ in 0..12 {
        let step = task.poll();
        if let Some(done) = step.done {
            return Err(format!("unexpected end {done:?}").into());
        }
        for op in step.ops {
            let id = op.id;
            if open_effect(task, op, &mut first, chunks)? {
                return Ok(id);
            }
        }
    }
    Err("missing first delta".into())
}

fn open_effect(
    task: &BridgeTask,
    op: crate::io::bridge::Op,
    first: &mut Option<Vec<u8>>,
    chunks: &mut Vec<Value>,
) -> Result<bool, Error> {
    match op.effect {
        Effect::Call { callback, .. } if callback == "body" => task.complete_json(op.id, json!({"encoded":"{}"})),
        Effect::Call { callback, .. } if callback == "endpoint" => {
            task.complete_json(op.id, json!({"origin":"http://127.0.0.1","url":"http://127.0.0.1/"}));
        }
        Effect::Fetch { .. } => task.complete_json(
            op.id,
            json!({
                "status":200,"headers":[["content-type","text/event-stream"]],"body":true
            }),
        ),
        Effect::Read { .. } => task.complete_bytes(op.id, first.take()),
        Effect::Emit(chunk) => {
            let delta = chunk.get("type") == Some(&json!("text-delta"));
            chunks.push(chunk);
            if delta {
                return Ok(true);
            }
            task.complete_json(op.id, Value::Null);
        }
        Effect::Sleep { .. } | Effect::Abort(_) => {}
        other => return Err(format!("unexpected opening {other:?}").into()),
    }
    Ok(false)
}

fn frame(value: Value) -> Vec<u8> {
    format!("data: {value}\n\n").into_bytes()
}

fn finish(stream: &mut Stream, chunks: &mut Vec<Value>) -> Result<(), Error> {
    for _ in 0..12 {
        let step = stream.external();
        if let Some(result) = step.done {
            return result.map(drop).map_err(|fault| fault.to_string().into());
        }
        for op in step.ops {
            match op.effect {
                Effect::Emit(chunk) => chunks.push(chunk),
                Effect::EmitBatch(batch) => chunks.extend(batch),
                Effect::DropBody | Effect::Abort(_) | Effect::Sleep { .. } => continue,
                Effect::Read { .. } => {
                    stream.task.complete_bytes(op.id, None);
                    continue;
                }
                other => return Err(format!("unexpected effect {other:?}").into()),
            }
            stream.task.complete_json(op.id, Value::Null);
        }
    }
    Err("missing EOF".into())
}

#[test]
fn response_bytes_to_run_completion() -> Result<(), Error> {
    let mut run = AgentRun::new(serde_json::from_value(json!({
        "provider":"offline","model":"gpt-6-luna","turn":1,"traceId":"trace","history":[],
        "tools":[],"maxParallel":1
    }))?)?;
    let start = run.start()?;
    let mut task = responses()?;
    let mut chunks = Vec::new();
    let first = opening(&mut task, &mut chunks)?;
    let mut stream = Stream::new(task);
    assert!(matches!(stream.demand(Some(first), 1.), Packet::Read { .. }));
    let delta = frame(json!({"type":"response.output_text.delta","output_index":0,
        "content_index":0,"item_id":"i","delta":"é"}));
    for byte in delta {
        match stream.bytes(Some(vec![byte]), 2.) {
            Packet::Read { body, delay } => {
                assert!(body > 0);
                assert!(delay.is_some());
            }
            Packet::Chunk(chunk) => chunks.push(chunk),
            Packet::External => return Err("unexpected transition".into()),
        }
    }
    assert!(matches!(stream.demand(None, 3.), Packet::Read { .. }));
    assert!(stream.wake(4.).is_some());
    let end = [
        frame(
            json!({"type":"response.output_item.done","item":{"type":"message","id":"i",
        "content":[{"type":"output_text","text":"Aé"}]}}),
        ),
        frame(
            json!({"type":"response.completed","response":{"id":"r","status":"completed",
        "output":[{"type":"message","id":"i","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":"Aé","annotations":[]}]}],
        "usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}}),
        ),
    ]
    .concat();
    assert!(matches!(stream.bytes(Some(end), 4.), Packet::External));
    finish(&mut stream, &mut chunks)?;
    let id = serde_json::to_value(start.effects.first().ok_or("missing model")?)?;
    let done = run.resume(serde_json::from_value(json!([
        {"kind":"model","id":id.get("id"),"chunks":chunks,"eof":true}
    ]))?)?;
    assert!(done.done.is_some());
    assert!(serde_json::to_string(&done.history)?.contains("Aé"));
    assert!(
        chunks
            .iter()
            .any(|chunk| chunk.pointer("/usage/outputTokens").and_then(Value::as_f64) == Some(2.))
    );
    assert!(
        serde_json::to_string(&done.events)?.contains("text-delta"),
        "{:?}",
        done.events
    );
    Ok(())
}

#[test]
fn emits_integral_chat_indices() {
    let chunk = serde_json::json!({"type":"text-delta","index":0.0});
    assert_eq!(
        super::encode_chunk(&chunk),
        "text-delta\n{\"type\":\"text-delta\",\"index\":0}"
    );
}

#[test]
fn a_body_read_and_an_adapter_share_the_published_block() -> Result<(), Error> {
    use crate::run_engine::JsonSession;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    let mut task = responses()?;
    let mut chunks = Vec::new();
    let first = opening(&mut task, &mut chunks)?;
    let mut stream = Stream::new(task);
    assert!(matches!(stream.demand(Some(first), 1.), Packet::Read { .. }));
    let owner = Rc::new(RefCell::new(Some(stream)));
    let feed = super::Feed::new(&owner, &Rc::new(Cell::new(None)));
    let mut session = JsonSession::new(
        &json!({
            "provider":"offline","model":"gpt-6-luna","maxParallel":1,"tools":[],"modelLimits":{"deadlines":{}}
        })
        .to_string(),
    )?;
    let input = json!({
        "runId":"test","traceId":"1234567890abcdef1234567890abcdef","spanId":"1234567890abcdef",
        "stamp":{"at":"2026-12-28T00:00:00.000Z","monotonicMs":1}
    });
    session.start_attached(&input.to_string(), 100., 1_000_000.)?;
    let id = u32::try_from(chunks.len())?;
    let mut packet = String::new();
    for (n, chunk) in chunks.into_iter().enumerate() {
        let ordinal = u32::try_from(n)?;
        if let Some(text) = chunk.get("text").and_then(Value::as_str) {
            packet = session.resume_text(0, text.to_owned(), &[f64::from(ordinal), 1., 2., 2.])?;
        } else {
            let wait = json!({"callStartedAt":1, "openedAt":2, "lastReadAt":2});
            let reply = json!({"kind":"model", "chunks":[chunk], "eof":false, "wait":wait});
            let receipt = json!([reply, [], "2026-12-28T00:00:00.000Z", 2, null, {}, true]);
            packet = session.advance_turn(0, ordinal, &receipt.to_string())?;
        }
    }
    assert!(packet.starts_with('^') && packet.contains(r#""text":"A""#));
    let data = frame(json!({"type":"response.output_text.delta","output_index":0,
        "content_index":0,"item_id":"i","delta":"é\n\"𐐀"}));
    let times = [f64::from(id), 1., 3., 4., 1.];
    assert!(session.resume_body(&feed, None, &[0., 1., 3., 4., 1.]).is_err());
    let repeat = session.resume_body(&feed, Some(data), &times)?;
    assert_eq!(repeat, format!("+{},600000\né\n\"𐐀", id + 1));
    Ok(())
}
