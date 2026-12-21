use ai_agent_sdk::{
    TokioHost,
    core::{
        http::{SseEvent, SseLimits, open_sse},
        io::{AbortController, AbortSignal, Host, HostError, HttpRequest, Value},
    },
};
use std::{error::Error, io, rc::Rc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

type TestResult = Result<(), Box<dyn Error>>;

async fn accept_request(listener: TcpListener) -> io::Result<TcpStream> {
    let (mut socket, _) = listener.accept().await?;
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(socket.read_u8().await?);
    }
    Ok(socket)
}

async fn serve_headers(socket: &mut TcpStream) -> io::Result<()> {
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n")
        .await
}

async fn write_chunk(socket: &mut TcpStream, chunk: &[u8]) -> io::Result<()> {
    socket.write_all(format!("{:x}\r\n", chunk.len()).as_bytes()).await?;
    socket.write_all(chunk).await?;
    socket.write_all(b"\r\n").await
}

fn request(url: String) -> HttpRequest {
    HttpRequest {
        method: "GET".into(),
        url,
        headers: vec![],
        body: None,
    }
}

#[tokio::test(flavor = "current_thread")]
async fn streams_chunked_http_split_inside_utf8() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/events", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let mut socket = accept_request(listener).await?;
        serve_headers(&mut socket).await?;
        for chunk in [
            b"\xef\xbb".as_slice(),
            b"\xbfevent: delta\r\ndata: ch\xc3",
            b"\xa0o \xf0\x9f",
            b"\x91\x8b\r\n\r",
            b"\ndata: [DONE]\n\n",
        ] {
            write_chunk(&mut socket, chunk).await?;
        }
        socket.write_all(b"0\r\n\r\n").await
    });

    let host = TokioHost::new()?;
    let mut stream = open_sse(&host, request(url), SseLimits::default(), &AbortSignal::default()).await?;
    assert_eq!(
        stream.next_event().await?,
        Some(SseEvent {
            event: Some("delta".into()),
            data: "chào 👋".into(),
        })
    );
    assert_eq!(
        stream.next_event().await?,
        Some(SseEvent {
            event: None,
            data: "[DONE]".into()
        })
    );
    assert_eq!(stream.next_event().await?, None);
    server.await??;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn aborting_a_pending_read_preserves_reason_and_closes_socket() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/events", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let mut socket = accept_request(listener).await?;
        serve_headers(&mut socket).await?;
        write_chunk(&mut socket, b"data: first\n\n").await?;
        socket.read(&mut [0]).await
    });

    let host = TokioHost::new()?;
    let controller = AbortController::new();
    let signal = controller.signal();
    let mut stream = open_sse(&host, request(url), SseLimits::default(), &signal).await?;
    assert_eq!(
        stream.next_event().await?,
        Some(SseEvent {
            event: None,
            data: "first".into()
        })
    );
    let reason = Value::from("operator cancelled");
    let (next, ()) = tokio::join!(stream.next_event(), async {
        tokio::task::yield_now().await;
        controller.abort(reason.clone());
    });
    assert_eq!(
        next.err().and_then(|error| error.host_error),
        Some(HostError::Aborted(reason))
    );
    assert_eq!(tokio::time::timeout(Duration::from_secs(2), server).await???, 0);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn aborting_before_response_headers_closes_socket() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/events", listener.local_addr()?);
    let controller = AbortController::new();
    let signal = controller.signal();
    let host = TokioHost::new()?;
    let (fetch, closed) = tokio::join!(host.fetch(request(url), &signal), async {
        let mut socket = accept_request(listener).await?;
        controller.abort("before headers");
        tokio::time::timeout(Duration::from_secs(2), socket.read(&mut [0])).await?
    });
    assert_eq!(fetch.err(), Some(HostError::Aborted(Value::from("before headers"))));
    assert_eq!(closed?, 0);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn registered_callbacks_can_borrow_local_state() -> TestResult {
    let prefix = Rc::new(String::from("local"));
    let host = TokioHost::new()?.with_callback("join", async move |value, _| {
        tokio::task::yield_now().await;
        Ok(Value::from(format!(
            "{} {}",
            prefix,
            value.as_str().unwrap_or_default()
        )))
    });
    let result = host
        .call("join", Value::from("callback"), &AbortSignal::default())
        .await?;
    assert_eq!(result, Value::from("local callback"));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn shared_sse_fixtures_match_binding_events_and_errors() -> TestResult {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/sse/collect.json"))?;
    for fixture in fixtures {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("http://{}", listener.local_addr()?);
        let server = tokio::spawn(serve_fixture(listener, fixture.clone()));
        let limits = serde_json::from_value(fixture_field(&fixture, "limits")?.clone())?;
        let (events, error) = collect_fixture(
            &TokioHost::new()?,
            request(format!("{origin}/events")),
            limits,
            fixture.get("abortAfterFirst"),
        )
        .await?;
        let mut expected = fixture_field(&fixture, "error")?.clone();
        if let Some(value) = expected.get_mut("message")
            && let Some(message) = value.as_str()
        {
            *value = Value::from(message.replace("{{origin}}", &origin));
        }
        assert_eq!(
            &Value::from(events),
            fixture_field(&fixture, "events")?,
            "{}",
            fixture_field(&fixture, "name")?
        );
        assert_eq!(error, expected, "{}", fixture_field(&fixture, "name")?);
        tokio::time::timeout(Duration::from_secs(2), server).await???;
    }
    Ok(())
}

async fn collect_fixture(
    host: &TokioHost,
    request: HttpRequest,
    limits: SseLimits,
    abort_after_first: Option<&Value>,
) -> Result<(Vec<Value>, Value), serde_json::Error> {
    let controller = AbortController::new();
    let signal = controller.signal();
    let mut events = Vec::new();
    let mut stream = match open_sse(host, request, limits, &signal).await {
        Ok(stream) => stream,
        Err(error) => return Ok((events, serde_json::to_value(error)?)),
    };
    loop {
        let next = if let Some(reason) = abort_after_first.filter(|_| events.len() == 1) {
            let (next, ()) = tokio::join!(stream.next_event(), async {
                tokio::task::yield_now().await;
                controller.abort(reason.clone());
            });
            next
        } else {
            stream.next_event().await
        };
        match next {
            Ok(Some(event)) => events.push(serde_json::to_value(event)?),
            Ok(None) => return Ok((events, Value::Null)),
            Err(error) => return Ok((events, serde_json::to_value(error)?)),
        }
    }
}

async fn serve_fixture(listener: TcpListener, fixture: Value) -> io::Result<()> {
    let mut socket = accept_request(listener).await?;
    let status = fixture
        .get("status")
        .and_then(Value::as_u64)
        .ok_or_else(invalid_fixture)?;
    let media = fixture
        .get("mediaType")
        .and_then(Value::as_str)
        .ok_or_else(invalid_fixture)?;
    let mut wire = format!("HTTP/1.1 {status} Fixture\r\nContent-Type: {media}\r\nTransfer-Encoding: chunked\r\n\r\n")
        .into_bytes();
    for chunk in fixture
        .get("chunks")
        .and_then(Value::as_array)
        .ok_or_else(invalid_fixture)?
    {
        let bytes = decode_chunk(chunk.as_str().ok_or_else(invalid_fixture)?)?;
        wire.extend(format!("{:x}\r\n", bytes.len()).bytes());
        wire.extend(bytes);
        wire.extend(b"\r\n");
    }
    let wait_for_abort = fixture.get("abortAfterFirst").is_some();
    if !wait_for_abort {
        wire.extend(b"0\r\n\r\n");
    }
    socket.write_all(&wire).await?;
    if wait_for_abort {
        assert_eq!(socket.read(&mut [0]).await?, 0);
    }
    Ok(())
}

fn decode_chunk(hex: &str) -> io::Result<Vec<u8>> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            if pair.len() != 2 {
                return Err(invalid_fixture());
            }
            u8::from_str_radix(std::str::from_utf8(pair).map_err(io::Error::other)?, 16).map_err(io::Error::other)
        })
        .collect()
}

fn fixture_field<'a>(fixture: &'a Value, name: &str) -> io::Result<&'a Value> {
    fixture.get(name).ok_or_else(invalid_fixture)
}

fn invalid_fixture() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed SSE parity fixture")
}
