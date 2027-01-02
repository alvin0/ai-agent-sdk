use super::*;
use crate::model::{ContentBlock, FinishReason, KnownStreamChunk, StreamChunk};
use serde_json::Value;

fn time() -> Moment {
    Moment {
        at: "2026-01-01T00:00:00.000Z".into(),
        elapsed_ms: 0.0,
    }
}

fn input() -> RunInput {
    RunInput {
        input: "hello".into(),
        run_id: "r1".into(),
        trace_id: "t1".into(),
        turn_trace_id: "turn1".into(),
        span_id: "1234567890abcdef".into(),
        started: time(),
        stream: true,
    }
}

fn session() -> Result<Session, Error> {
    let definition = Definition {
        id: "demo".into(),
        provider: "mock".into(),
        model: "m-1".into(),
        ..Definition::default()
    };
    Session::open(&definition, time())
}

#[test]
fn send_and_reuse_after_abort() -> Result<(), Error> {
    fn require_send<T: Send>() {}
    require_send::<Session>();
    require_send::<Packet>();
    let mut session = session()?;
    let first = session.start(input())?;
    assert!(matches!(first.events.first(), Some(Event::AgentStart)));
    assert!(session.start(input()).is_err());
    assert!(session.snapshot().is_err());
    let last = session.abort(time(), "stopped".into())?;
    assert!(matches!(
        last.end.map(|end| end.result),
        Some(Err(Error::Cancelled { .. }))
    ));
    assert!(session.history().iter().any(|m| m.role() == Role::User));
    let second = session.start(RunInput {
        run_id: "r2".into(),
        ..input()
    })?;
    assert!(
        matches!(second.effects.as_slice(), [Effect::Model { .. }]),
        "{:?} {:?}",
        second.effects,
        second.end
    );
    Ok(())
}

#[test]
fn typed_session_shares_history_and_event_order() -> Result<(), Error> {
    let mut session = session()?;
    let first = session.start(input())?;
    let [Effect::Model { id, messages, .. }] = first.effects.as_slice() else {
        return Err(Error::host(format!("unexpected effects {:?}", first.effects)));
    };
    assert_eq!(messages.len(), 2);
    let block = ContentBlock {
        kind: "text".into(),
        fields: [("text".into(), Value::from("hello"))].into_iter().collect(),
    };
    let chunks = [
        KnownStreamChunk::BlockEnd {
            index: 0,
            block,
            extra: Default::default(),
        },
        KnownStreamChunk::Finish {
            reason: FinishReason::new("stop"),
            extra: Default::default(),
        },
    ]
    .into_iter()
    .map(StreamChunk::Known)
    .collect();
    let packet = session.resume(Receipts {
        estimate: None,
        replies: vec![Completion::Model {
            id: *id,
            chunks,
            eof: true,
            wait: None,
            sizes: Vec::new(),
        }],
        at: time(),
        model: Some(CallTiming {
            cleanup: None,
            attempts: Default::default(),
            id: "call".into(),
            span_id: "1234567890abcdef".into(),
            started: time(),
            first_output_ms: None,
        }),
    })?;
    assert!(matches!(packet.events.last(), Some(Event::AgentEnd)));
    let response = packet.end.ok_or_else(|| Error::host("missing end"))?.result?;
    assert_eq!(response.reason, EndReason::Completed);
    assert_eq!(response.text, "hello");
    assert_eq!(response.report.model_calls, 1);
    assert_eq!(response.messages.len(), 2);
    assert!(
        session
            .history()
            .iter()
            .zip(&response.messages)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
    Ok(())
}
