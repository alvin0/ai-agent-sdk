use super::{BatchMode, EventQueue, Limits, PushFault, QueueFault, RunEvents, Take};
use crate::run_engine::{Event, TextPhase};

#[test]
fn a_rejected_batch_does_not_change_the_existing_queue() {
    let mut queue = EventQueue::new(Limits {
        max_events: 2,
        max_bytes: usize::MAX,
    });
    let first = Event::TextDelta {
        index: 1,
        text: "first".into(),
        phase: TextPhase::Unknown,
    };
    let second = Event::TextDelta {
        index: 2,
        text: "second".into(),
        phase: TextPhase::Unknown,
    };
    let rejected = Event::TextDelta {
        index: 3,
        text: "rejected".into(),
        phase: TextPhase::Unknown,
    };
    assert!(queue.enqueue(&[first]).is_ok());
    assert!(matches!(
        queue.enqueue(&[second, rejected]),
        Err(PushFault::Bound(QueueFault::EventLimit))
    ));
    queue.close(false);
    assert!(matches!(queue.take(), Take::Batch(json) if json.contains("first") && !json.contains("rejected")));
    assert!(matches!(queue.take(), Take::Closed));
}

#[test]
fn drains_available_batches_in_order_with_one_read() {
    let mut queue = EventQueue::new(Limits {
        max_events: 4,
        max_bytes: 512,
    });
    assert!(queue.enqueue(&["first", "second"]).is_ok());
    assert!(queue.enqueue(&["third"]).is_ok());
    assert!(matches!(queue.take(), Take::Batch(data) if data == r#"["first","second","third"]"#));
    assert!(matches!(queue.take(), Take::Pending));
    assert!(queue.enqueue(&["fourth", "fifth", "sixth", "seventh"]).is_ok());
}

#[test]
fn waiting_read_delivers_directly_then_returns_to_bounded_queue() -> Result<(), Box<dyn std::error::Error>> {
    let events = RunEvents::new(2.0, 256.0)?;
    assert_eq!(events.take()?, "");
    let escaped = crate::js_json_utf16::from_units([0xd800, 0xe000, 0x0020]);
    let first = events.publish(&[escaped.clone(), "second".to_owned()], false, BatchMode::Buffered)?;
    assert!(first.ready);
    let packet = first.batch.ok_or("queued reader missed publication")?;
    let published = crate::js_json_utf16::decode_with(packet.0, true);
    assert!(published.starts_with("[\"\\ud800\u{e000} "));
    let second = events.publish(&["third"], false, BatchMode::Buffered)?;
    assert!(second.batch.is_none());
    assert_eq!(events.take()?, r#"["third"]"#);
    assert_eq!(events.take()?, "");
    let terminal = events.publish(&["last"], true, BatchMode::Buffered)?;
    assert_eq!(
        terminal.batch.as_ref().map(super::EncodedEvents::as_json),
        Some(r#"["last"]"#)
    );
    assert_eq!(events.take()?, "null");
    Ok(())
}

#[test]
fn caller_driven_turn_receives_the_step_without_an_event_queue_read() -> Result<(), Box<dyn std::error::Error>> {
    let events = RunEvents::new(2.0, 256.0)?;
    let delivery = events.publish(&["first", "second"], false, BatchMode::Inline)?;
    assert!(delivery.ready);
    assert_eq!(
        delivery.batch.as_ref().map(super::EncodedEvents::as_json),
        Some(r#"["first","second"]"#)
    );
    let terminal = events.publish(&["last"], true, BatchMode::Inline)?;
    assert_eq!(
        terminal.batch.as_ref().map(super::EncodedEvents::as_json),
        Some(r#"["last"]"#)
    );
    assert_eq!(events.take()?, "null");
    Ok(())
}

#[test]
fn counts_public_json_number_widths_without_reencoding_the_event() {
    let value = serde_json::json!({ "elapsed": 1.0, "code": "1.0" });
    let width = r#"{"elapsed":1,"code":"1.0"}"#.len();
    let mut fits = EventQueue::new(Limits {
        max_events: 1,
        max_bytes: width,
    });
    assert!(fits.enqueue(std::slice::from_ref(&value)).is_ok());
    let mut fails = EventQueue::new(Limits {
        max_events: 1,
        max_bytes: width - 1,
    });
    assert!(matches!(
        fails.enqueue(&[value]),
        Err(PushFault::Bound(QueueFault::ByteLimit))
    ));
}

#[test]
fn counts_utf8_at_the_delivery_boundary() {
    for limit in [0, 8, 1024] {
        let mut queue = EventQueue::new(Limits {
            max_events: 1,
            max_bytes: limit,
        });
        let event = Event::TextDelta {
            index: 0,
            text: "🧪🧪".into(),
            phase: TextPhase::Unknown,
        };
        let result = queue.enqueue(&[event]);
        assert_eq!(result.is_ok(), limit == 1024);
    }
}

#[test]
fn attached_batches_keep_capacity_until_the_reader_acknowledges() -> Result<(), Box<dyn std::error::Error>> {
    for limit in 1..=32 {
        let queue = RunEvents::attached(f64::from(limit), 1_000_000.0)?;
        for _ in 0..limit {
            let sent = queue.publish(&[1], false, BatchMode::Buffered)?;
            assert_eq!(sent.batch.as_ref().map(super::EncodedEvents::as_json), Some("[1]"));
        }
        assert!(queue.publish(&[2], false, BatchMode::Buffered).is_err());
        queue.request_batch()?;
        let sent = queue.publish(&[3], true, BatchMode::Buffered)?;
        assert_eq!(sent.batch.as_ref().map(super::EncodedEvents::as_json), Some("[3]"));
    }
    Ok(())
}

#[test]
fn consecutive_attached_publications_keep_both_batches() -> Result<(), Box<dyn std::error::Error>> {
    let queue = RunEvents::attached(8.0, 1024.0)?;
    let first = queue.publish(&[1, 2], false, BatchMode::Buffered)?;
    let second = queue.publish(&[3], true, BatchMode::Buffered)?;
    assert_eq!(
        first.then(second).batch.as_ref().map(super::EncodedEvents::as_json),
        Some("[1,2,3]")
    );
    Ok(())
}

#[test]
fn attached_width_switch_accounts_for_prior_receipts_once() -> Result<(), Box<dyn std::error::Error>> {
    for digits in [1.0, 1e-6, 1e19, -0.0] {
        let prefix = ryu_js::Buffer::new().format(digits).len();
        for extra in [0, 1] {
            let queue = RunEvents::attached(3.0, 1024.0)?;
            let first = queue.publish(&[digits], false, BatchMode::Buffered)?;
            assert!(first.batch.is_some());
            let value = "x".repeat(1024 - prefix - 2 + extra);
            assert_eq!(queue.publish(&[value], false, BatchMode::Buffered).is_ok(), extra == 0);
            queue.request_batch()?;
            let last = queue.publish(&[true], true, BatchMode::Buffered)?;
            assert_eq!(last.batch.as_ref().map(super::EncodedEvents::as_json), Some("[true]"));
        }
    }
    Ok(())
}

#[test]
fn outstanding_publication_is_immutable_while_queue_grows() -> Result<(), Box<dyn std::error::Error>> {
    let queue = RunEvents::attached(8.0, 1_000_000.0)?;
    let first = queue.publish(&[1], false, BatchMode::Inline)?;
    let second = queue.publish(&[2], false, BatchMode::Inline)?;
    let third = queue.publish(&[3], false, BatchMode::Inline)?;
    assert_eq!(first.batch.as_ref().map(super::EncodedEvents::as_json), Some("[1]"));
    assert_eq!(second.batch.as_ref().map(super::EncodedEvents::as_json), Some("[2]"));
    queue.request_batch()?;
    assert_eq!(
        first
            .then(second)
            .then(third)
            .batch
            .as_ref()
            .map(super::EncodedEvents::as_json),
        Some("[1,2,3]")
    );
    Ok(())
}

#[test]
fn admission_tracks_partial_reads_across_frames() -> Result<(), Box<dyn std::error::Error>> {
    let queue = RunEvents::attached(3.0, 15.0)?;
    let first = queue.publish_batch(&["aaa", "bb"], (false, BatchMode::Buffered), Some(""))?;
    assert!(first.admission.is_none());
    let next = queue.publish_batch(&["x", "yyyyy", "zzzzzzzz", "x"], (true, BatchMode::Buffered), Some(""))?;
    assert_eq!(next.admission.ok_or("missing bounded delivery")?.reads, [0, 1, 4, 4]);
    Ok(())
}

#[test]
fn deferred_queue_recovers_individual_charges_in_reader_order() -> Result<(), Box<dyn std::error::Error>> {
    let queue = RunEvents::attached(3.0, 1_000_000.0)?;
    for row in ["first", "second"] {
        let part = queue.publish_batch(&[row], (false, BatchMode::Buffered), Some(""))?;
        assert!(part.admission.is_none());
    }
    let next = queue.publish_batch(&["third", "fourth", "fifth"], (true, BatchMode::Buffered), Some(""))?;
    assert_eq!(next.admission.ok_or("missing bounded delivery")?.reads, [0, 1, 2]);
    Ok(())
}

#[test]
fn a_reserved_frame_counts_until_acknowledged() -> Result<(), Box<dyn std::error::Error>> {
    let queue = RunEvents::attached(2., 8.)?;
    assert!(!queue.reserve_frame(9)?);
    assert!(queue.reserve_frame(8)?);
    assert!(!queue.reserve_frame(1)?);
    let next = queue.publish_batch(&[1], (false, BatchMode::Buffered), Some(""))?;
    let admission = next
        .admission
        .ok_or("unacknowledged frame should consume the byte budget")?;
    assert_eq!(admission.prior, 1);
    assert_eq!(admission.reads, vec![1]);
    queue.request_batch()?;
    assert!(queue.reserve_frame(7)?);
    let next = queue.publish_batch(&[1], (false, BatchMode::Buffered), Some(""))?;
    assert!(next.admission.is_none());
    Ok(())
}
