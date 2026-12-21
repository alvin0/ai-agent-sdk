use super::*;
use crate::io::{
    AbortController, Value,
    executor::{LocalTask, block_on},
    testing::{BodyStep, ScriptedHost},
};
use std::task::{Context, Poll, Waker};

fn request() -> HttpRequest {
    HttpRequest {
        method: "GET".into(),
        url: "https://example.test/sse".into(),
        headers: vec![],
        body: None,
    }
}

fn response(steps: Vec<BodyStep>) -> HttpResponse<Option<Vec<BodyStep>>> {
    HttpResponse {
        status: 200,
        headers: vec![("Content-Type".into(), " Text/Event-Stream ; charset=utf-8".into())],
        body: Some(steps),
    }
}

fn scripted(steps: Vec<BodyStep>) -> ScriptedHost {
    let host = ScriptedHost::default();
    host.responses.borrow_mut().push_back(Ok(response(steps)));
    host
}

fn chunk(bytes: impl AsRef<[u8]>) -> BodyStep {
    BodyStep::Chunk(bytes.as_ref().to_vec())
}

fn event(name: Option<&str>, data: &str) -> SseEvent {
    SseEvent {
        event: name.map(str::to_owned),
        data: data.into(),
    }
}

async fn collect(steps: Vec<BodyStep>, limits: SseLimits) -> Result<Vec<SseEvent>, SseError> {
    let host = scripted(steps);
    let mut stream = open_sse(&host, request(), limits, &AbortSignal::default()).await?;
    let mut events = vec![];
    while let Some(event) = stream.next_event().await? {
        events.push(event);
    }
    Ok(events)
}

#[test]
fn utf8_bom_and_crlf_at_every_byte_boundary() -> Result<(), SseError> {
    let wire = "\u{feff}event: delta\r\ndata: xin\r\ndata: chào 👋\r\n\r\n";
    let expected = vec![event(Some("delta"), "xin\nchào 👋")];
    for split in 0..=wire.len() {
        if let Some((first, second)) = wire.as_bytes().split_at_checked(split) {
            assert_eq!(
                block_on(collect(vec![chunk(first), chunk(second)], SseLimits::default()))?,
                expected
            );
        }
    }
    let steps = wire.as_bytes().chunks(1).map(chunk).collect();
    assert_eq!(block_on(collect(steps, SseLimits::default()))?, expected);
    Ok(())
}

#[test]
fn malformed_split_utf8_has_whatwg_replacements() {
    let steps = vec![chunk(b"data: \xf0\x9f"), chunk(b"A\x80\n\n")];
    assert_eq!(
        block_on(collect(steps, SseLimits::default())),
        Ok(vec![event(None, "\u{fffd}A\u{fffd}")])
    );
}

#[test]
fn cr_lf_ids_retry_unknown_fields_empty_data_and_eof() -> Result<(), SseError> {
    let steps = vec![
        chunk("retry: 1\rid: opaque\rdata:\r\r"),
        chunk("unknown: ignor"),
        chunk("ed\n"),
        chunk("event: delta\nevent\ndata: next\n\ndata: truncated"),
    ];
    assert_eq!(
        block_on(collect(steps, SseLimits::default()))?,
        vec![event(None, ""), event(None, "next")]
    );
    Ok(())
}

#[test]
fn parser_reports_comments_without_emitting_them() -> Result<(), SseError> {
    let mut comments = 0;
    let mut pending = VecDeque::new();
    parser::Parser::new(&SseLimits::default())
        .feed(b": keepalive\n\ndata: value\n\n", &mut pending, &mut || comments += 1)?;
    assert_eq!(comments, 1);
    assert_eq!(pending.pop_front(), Some(event(None, "value")));
    assert!(pending.is_empty());
    Ok(())
}

#[test]
fn character_limit_counts_utf16_and_partial_lines() -> Result<(), SseError> {
    let limits = SseLimits {
        max_event_chars: 2,
        ..SseLimits::default()
    };
    assert_eq!(
        block_on(collect(vec![chunk("data: 👋\n\n")], limits.clone()))?,
        vec![event(None, "👋")]
    );
    let error = Err(SseError::new(
        "HTTP_SSE_LIMIT_EXCEEDED",
        "provider SSE event buffer character limit exceeded",
    ));
    assert_eq!(block_on(collect(vec![chunk("data: 👋a\n\n")], limits)), error);
    assert_eq!(
        block_on(collect(
            vec![chunk(format!("data: {}", "x".repeat(1_048_577)))],
            SseLimits::default()
        )),
        error
    );
    Ok(())
}

#[test]
fn event_limit_suppresses_failed_chunk_and_drops_body() -> Result<(), SseError> {
    let host = scripted(vec![chunk("data: a\n\n"), chunk("data: b\n\ndata: c\n\n")]);
    let limits = SseLimits {
        max_events: 2,
        ..SseLimits::default()
    };
    let mut stream = block_on(open_sse(&host, request(), limits, &AbortSignal::default()))?;
    assert_eq!(block_on(stream.next_event())?, Some(event(None, "a")));
    assert_eq!(
        block_on(stream.next_event()),
        Err(SseError::new(
            "HTTP_SSE_LIMIT_EXCEEDED",
            "provider SSE event buffer event-count limit exceeded",
        ))
    );
    assert_eq!(host.open_bodies(), 0);
    assert_eq!(block_on(stream.next_event())?, None);
    Ok(())
}

#[test]
fn enforces_byte_and_chunk_limits_counting_empty_chunks() {
    let limits = SseLimits {
        max_response_bytes: 4,
        max_response_chunks: 2,
        ..SseLimits::default()
    };
    let steps = vec![chunk("12"), chunk("345")];
    assert_eq!(
        block_on(collect(steps, limits.clone())),
        Err(response::limit_error("provider", 4, "byte"))
    );
    let steps = vec![chunk("12"), chunk(""), chunk("345")];
    assert_eq!(
        block_on(collect(steps, limits)),
        Err(response::limit_error("provider", 2, "chunk"))
    );
}

#[test]
fn response_metadata_validates_status_media_body_and_declared_bytes() {
    let limits = SseLimits {
        max_response_bytes: 4,
        ..SseLimits::default()
    };
    let mut headers = response(vec![]).headers;
    assert_eq!(
        response::validate(&[], true, &limits),
        Err(SseError::new(
            "HTTP_STREAM_MEDIA_TYPE_INVALID",
            "provider response is not text/event-stream"
        ))
    );
    assert_eq!(
        response::validate(&headers, false, &limits),
        Err(SseError::new("STREAM_CLOSED", "provider returned no response body"))
    );
    let error = response::validate_status(401, "provider", "https://example.test").err();
    assert_eq!(error.as_ref().map(|error| error.code.as_ref()), Some("AUTH"));
    assert_eq!(error.as_ref().and_then(|error| error.status), Some(401));
    headers.push(("Content-Length".into(), "999999999999999999999999999999".into()));
    assert_eq!(
        response::validate(&headers, true, &limits),
        Err(response::limit_error("provider", 4, "byte"))
    );
    headers.push(("content-length".into(), "8".into()));
    assert_eq!(response::validate(&headers, true, &limits), Ok(()));
}

#[test]
fn consumer_drop_releases_unfinished_body() -> Result<(), SseError> {
    let host = scripted(vec![chunk("data: value\n\n"), BodyStep::Wait(100)]);
    let mut stream = block_on(open_sse(
        &host,
        request(),
        SseLimits::default(),
        &AbortSignal::default(),
    ))?;
    assert_eq!(block_on(stream.next_event())?, Some(event(None, "value")));
    assert_eq!(host.open_bodies(), 1);
    drop(stream);
    assert_eq!(host.open_bodies(), 0);
    Ok(())
}

#[test]
fn comment_chunks_reset_idle_but_do_not_extend_overall_deadline() -> Result<(), SseError> {
    let limits = SseLimits {
        idle_timeout_ms: 10,
        ..SseLimits::default()
    };
    let host = scripted(vec![
        BodyStep::Wait(8),
        chunk(": heartbeat\n"),
        BodyStep::Wait(8),
        chunk(": heartbeat\n"),
        BodyStep::Wait(8),
        chunk("data: done\n\n"),
    ]);
    let controller = AbortController::new();
    let signal = controller.signal();
    let mut stream = block_on(open_sse(&host, request(), limits, &signal))?;
    let mut task = LocalTask::new(stream.next_event());
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(task.poll(&mut cx), Poll::Pending);
    for _ in 0..2 {
        host.advance_ms(8);
        assert_eq!(task.poll(&mut cx), Poll::Pending);
    }
    controller.abort("request deadline");
    assert_eq!(
        task.poll(&mut cx),
        Poll::Ready(Some(Err(HostError::Aborted(Value::from("request deadline")).into())))
    );
    assert_eq!(host.open_bodies(), 0);
    Ok(())
}

#[test]
fn idle_expires_despite_empty_chunks_and_releases_stalled_body() -> Result<(), SseError> {
    let limits = SseLimits {
        idle_timeout_ms: 10,
        ..SseLimits::default()
    };
    let host = scripted(vec![BodyStep::Wait(5), chunk(""), BodyStep::Wait(100)]);
    let mut stream = block_on(open_sse(&host, request(), limits, &AbortSignal::default()))?;
    let mut task = LocalTask::new(stream.next_event());
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(task.poll(&mut cx), Poll::Pending);
    host.advance_ms(5);
    assert_eq!(task.poll(&mut cx), Poll::Pending);
    host.advance_ms(5);
    assert_eq!(
        task.poll(&mut cx),
        Poll::Ready(Some(Err(SseError::new(
            "TIMEOUT",
            "provider stream idle for more than 10ms"
        ),)))
    );
    assert_eq!(host.open_bodies(), 0);
    Ok(())
}

#[test]
fn heartbeat_keeps_pending_event_alive_past_initial_idle_deadline() -> Result<(), SseError> {
    let host = scripted(vec![
        BodyStep::Wait(8),
        chunk(": heartbeat\r"),
        chunk(""),
        BodyStep::Wait(8),
        chunk("\ndata: done\r\n\r\n"),
    ]);
    let limits = SseLimits {
        idle_timeout_ms: 10,
        ..SseLimits::default()
    };
    let mut stream = block_on(open_sse(&host, request(), limits, &AbortSignal::default()))?;
    let mut task = LocalTask::new(stream.next_event());
    let mut cx = Context::from_waker(Waker::noop());
    assert_eq!(task.poll(&mut cx), Poll::Pending);
    host.advance_ms(8);
    assert_eq!(task.poll(&mut cx), Poll::Pending);
    host.advance_ms(8);
    assert_eq!(task.poll(&mut cx), Poll::Ready(Some(Ok(Some(event(None, "done"))))));
    Ok(())
}

#[test]
fn terminal_finish_is_held_until_eof_and_rejects_extra_chunks() -> Result<(), SseError> {
    block_on(async {
        let mut guard = TerminalFinish::new("provider");
        let mut chunks = [("delta", false), ("finish", true)].into_iter();
        assert_eq!(guard.next(async || Ok(chunks.next())).await?, Some("delta"));
        assert_eq!(guard.next(async || Ok(chunks.next())).await?, Some("finish"));
        assert_eq!(guard.next(async || Ok(chunks.next())).await?, None);

        let mut guard = TerminalFinish::new("provider");
        let mut chunks = [("finish", true), ("late", false)].into_iter();
        assert_eq!(
            guard.next(async || Ok(chunks.next())).await,
            Err(SseError::new(
                "MALFORMED_RESPONSE",
                "provider protocol emitted output after its terminal finish",
            ))
        );
        Ok(())
    })
}

#[test]
fn terminal_guard_preserves_visible_output_before_missing_finish() -> Result<(), SseError> {
    block_on(async {
        let mut guard = TerminalFinish::new("provider");
        let mut chunk = Some(("delta", false));
        assert_eq!(guard.next(async || Ok(chunk.take())).await?, Some("delta"));
        assert_eq!(
            guard.next(async || Ok(chunk.take())).await,
            Err(SseError::new(
                "STREAM_CLOSED",
                "provider response ended before a terminal finish",
            ))
        );
        Ok(())
    })
}
