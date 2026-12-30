use super::{
    Action, Credential, Exchange, Generation, InvalidReceipt, ProviderCall, Receipt, Retry, SyncEffects, Target,
};
use crate::io::HttpResponse;
use serde_json::json;
type Test = Result<(), Box<dyn std::error::Error>>;

fn call() -> Exchange {
    timed_call(None)
}

fn timed_call(ms: Option<u64>) -> Exchange {
    let target = Target {
        url: "https://example.test/v1/responses".into(),
        origin: "https://example.test".into(),
        headers: vec![("accept".into(), "text/event-stream".into())],
        credential: Some(Credential::Bearer),
    };
    let generation = Generation {
        provider: "local".into(),
        display_name: "Offline".into(),
        model: "gpt-6-luna".into(),
        protocol: "openai-responses".into(),
        options: json!({}),
    };
    ProviderCall::new(generation, target, "{}".into())
        .limits(Default::default(), ms)
        .retry(Retry {
            max_retries: 1,
            initial_delay_ms: 50,
            max_delay_ms: 2000,
            codes: vec!["RATE_LIMIT".into()],
        })
        .start(SyncEffects {
            now: Box::new(|| 1.0),
            monotonic: Box::new(|| 1.0),
            random: Box::new(|_| Ok(())),
            log: Box::new(|_, _| {}),
        })
}

fn authorize(exchange: &mut Exchange) -> Test {
    let packet = exchange.poll()?;
    let [Action::Credential(ticket, Credential::Bearer)] = packet.actions.as_slice() else {
        return Err("credential expected".into());
    };
    assert_eq!(exchange.complete(*ticket, Receipt::Elapsed), Err(InvalidReceipt));
    exchange.complete(*ticket, Receipt::Ready)?;
    assert_eq!(exchange.complete(*ticket, Receipt::Ready), Err(InvalidReceipt));
    Ok(())
}

fn send(exchange: &mut Exchange, status: u16) -> Test {
    let packet = exchange.poll()?;
    let [Action::Send(ticket, request)] = packet.actions.as_slice() else {
        return Err("expected send".into());
    };
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, "https://example.test/v1/responses");
    assert_eq!(request.headers, [("accept".into(), "text/event-stream".into())]);
    assert_eq!(request.body.as_deref(), Some(b"{}".as_slice()));
    exchange.complete(
        *ticket,
        Receipt::Head(HttpResponse {
            status,
            body: status == 200,
            headers: vec![
                ("retry-after".into(), "1".into()),
                ("content-type".into(), "text/event-stream".into()),
            ],
        }),
    )?;
    Ok(())
}

fn content() -> Vec<u8> {
    let item = json!({"id":"i","type":"message","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":"A","annotations":[]}]});
    [
        json!({"type":"response.output_item.added","item":{"type":"message","id":"i"}}),
        json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"item_id":"i","delta":"A"}),
        json!({"type":"response.output_item.done","item":item}),
        json!({"type":"response.completed","response":{"id":"r","status":"completed","output":[item]}}),
    ]
    .into_iter()
    .map(|value| format!("data: {value}\n\n"))
    .collect::<String>()
    .into_bytes()
}

#[test]
fn one_read_yields_ordered_typed_chunks_and_closes_the_body() -> Test {
    let mut exchange = call();
    authorize(&mut exchange)?;
    send(&mut exchange, 200)?;
    let mut first = Some(content());
    let mut closed = false;
    let mut chunks = Vec::new();
    for _ in 0..12 {
        let packet = exchange.poll()?;
        for action in packet.actions {
            match action {
                Action::Read(ticket, _) => exchange.complete(ticket, Receipt::Bytes(first.take()))?,
                Action::Chunks(ticket, batch) => {
                    assert!(
                        !chunks.is_empty() || batch.len() == 3,
                        "expected three chunks in the first delivery"
                    );
                    chunks.extend(batch);
                    exchange.complete(ticket, Receipt::Consumed)?;
                }
                Action::Close(_) => closed = true,
                Action::Wait(..) | Action::Cancel(_) => {}
                _ => return Err("unexpected host effect".into()),
            }
        }
        if let Some(result) = packet.result {
            assert!(result.is_ok(), "{result:?}");
            assert!(closed);
            assert!(first.is_none());
            let output = serde_json::to_value(chunks)?;
            assert_eq!(output.pointer("/0/type"), Some(&json!("block-start")));
            assert_eq!(output.pointer("/1/text"), Some(&json!("A")));
            assert_eq!(output.pointer("/3/type"), Some(&json!("finish")));
            return Ok(());
        }
    }
    Err("missing terminal result".into())
}

#[test]
fn eligible_failures_reuse_the_wire_after_a_bounded_delay() -> Test {
    let mut exchange = call();
    authorize(&mut exchange)?;
    send(&mut exchange, 429)?;
    let delay = exchange
        .poll()?
        .actions
        .into_iter()
        .find_map(|action| {
            if let Action::Wait(ticket, 1000) = action {
                Some(ticket)
            } else {
                None
            }
        })
        .ok_or("missing retry timer")?;
    exchange.complete(delay, Receipt::Elapsed)?;
    send(&mut exchange, 429)?;
    let result = exchange.poll()?.result.ok_or("missing result")?;
    let error = result.err().ok_or("expected exhausted retries")?;
    assert_eq!(error.code, "RATE_LIMIT");
    assert_eq!(error.status, Some(429));
    Ok(())
}

#[test]
fn abort_cancels_the_pending_read_and_disposes_the_response() -> Test {
    let mut exchange = call();
    authorize(&mut exchange)?;
    send(&mut exchange, 200)?;
    let action = exchange.poll()?;
    assert!(action.actions.iter().any(|op| matches!(op, Action::Read(..))));
    exchange.abort();
    let final_packet = exchange.poll()?;
    assert!(final_packet.actions.iter().any(|op| matches!(op, Action::Close(_))));
    let error = final_packet
        .result
        .ok_or("missing terminal result")?
        .err()
        .ok_or("expected abort")?;
    assert_eq!(error.code, "ABORTED");
    Ok(())
}

#[test]
fn delivery_can_expire_before_the_next_consumer_poll() -> Test {
    let mut exchange = call();
    authorize(&mut exchange)?;
    send(&mut exchange, 200)?;
    let read = exchange
        .poll()?
        .actions
        .into_iter()
        .find_map(|action| match action {
            Action::Read(id, _) => Some(id),
            _ => None,
        })
        .ok_or("expected body read")?;
    exchange.complete(read, Receipt::Bytes(Some(content())))?;
    let mut elapsed = None;
    let mut delivery = None;
    for action in exchange.poll()?.actions {
        match action {
            Action::Wait(id, _) => elapsed = Some(id),
            Action::Chunks(id, _) => delivery = Some(id),
            _ => {}
        }
    }
    let delivery = delivery.ok_or("missing delivery")?;
    exchange.complete(elapsed.ok_or("missing idle timer during delivery")?, Receipt::Elapsed)?;
    let result = exchange.poll()?;
    assert!(result.actions.iter().any(|op| matches!(op, Action::Close(_))));
    assert!(
        result
            .actions
            .iter()
            .any(|op| matches!(op, Action::Cancel(id) if *id == delivery))
    );
    let failure = result
        .result
        .ok_or("missing terminal result")?
        .err()
        .ok_or("expected timeout")?;
    assert_eq!(failure.code, "TIMEOUT");
    assert_eq!(exchange.complete(delivery, Receipt::Consumed), Err(InvalidReceipt));
    Ok(())
}

fn terminal_delivery() -> Result<(Exchange, super::Ticket, super::Ticket), Box<dyn std::error::Error>> {
    let mut exchange = timed_call(Some(900));
    authorize(&mut exchange)?;
    let mut elapsed = None;
    for action in exchange.poll()?.actions {
        match action {
            Action::Wait(id, 900) => elapsed = Some(id),
            Action::Send(id, _) => exchange.complete(
                id,
                Receipt::Head(HttpResponse {
                    status: 200,
                    body: true,
                    headers: vec![("content-type".into(), "text/event-stream".into())],
                }),
            )?,
            _ => {}
        }
    }
    let mut data = Some(content());
    for _ in 0..10 {
        for action in exchange.poll()?.actions {
            match action {
                Action::Read(id, _) => exchange.complete(id, Receipt::Bytes(data.take()))?,
                Action::Chunks(id, rows) if rows.len() == 1 => {
                    return Ok((exchange, elapsed.ok_or("missing attempt deadline")?, id));
                }
                Action::Chunks(id, _) => exchange.complete(id, Receipt::Consumed)?,
                _ => {}
            }
        }
    }
    Err("missing final delivery".into())
}

#[test]
fn simultaneous_receipts_prioritize_abort_then_attempt_then_delivery() -> Test {
    for abort in [false, true] {
        let (mut exchange, timer, delivery) = terminal_delivery()?;
        exchange.complete(delivery, Receipt::Consumed)?;
        exchange.complete(timer, Receipt::Elapsed)?;
        if abort {
            exchange.abort();
        }
        let result = exchange.poll()?.result.ok_or("incomplete exchange")?;
        let failure = result.err().ok_or("delivery won after expiry")?;
        assert_eq!(failure.code, if abort { "ABORTED" } else { "TIMEOUT" });
    }
    Ok(())
}
