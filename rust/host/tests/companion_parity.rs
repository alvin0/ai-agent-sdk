use ai_agent_sdk::{
    TokioHost,
    core::{
        code_mode,
        io::{AbortSignal, Value},
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[tokio::test(flavor = "current_thread")]
async fn code_mode_replays_host_result_shaping() -> TestResult {
    let records: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/code-mode/portable.json"))?;
    for record in records.iter().filter(|v| v.get("op").is_some_and(|op| op == "output")) {
        let fields = record.get("args").and_then(Value::as_array).ok_or("missing args")?;
        let [run, limits, tools_used] = fields.as_slice() else {
            return Err("invalid output args".into());
        };
        let reply = serde_json::json!({"run": run, "toolsUsed": tools_used});
        let host = TokioHost::new()?.with_callback("executeProgram", async move |_, _| Ok(reply.clone()));
        let result = code_mode::run(&host, limits.clone(), &AbortSignal::default()).await?;
        assert_eq!(Some(&result), record.get("expected"));
    }
    Ok(())
}

#[cfg(feature = "companion-a2a")]
mod a2a {
    use super::*;
    use ai_agent_sdk::core::{
        a2a::{Sse, call},
        io::{ByteStream, Host, HttpRequest},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[tokio::test(flavor = "current_thread")]
    async fn rpc_envelopes_and_sse_match_typescript_over_http() -> TestResult {
        let fixtures = [
            include_str!("../../../tests/fixtures/parity/a2a/rpc.json"),
            include_str!("../../../tests/fixtures/parity/a2a/rpc-decimal-id.json"),
        ]
        .into_iter()
        .map(serde_json::from_str::<Vec<Value>>)
        .collect::<Result<Vec<_>, _>>()?;
        for fixture in fixtures.into_iter().flatten() {
            replay(fixture).await?;
        }
        Ok(())
    }

    async fn replay(fixture: Value) -> TestResult {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/", listener.local_addr()?);
        let wire = fixture
            .get("wire")
            .and_then(Value::as_str)
            .ok_or("missing wire bytes")?
            .to_owned();
        let request = fixture.get("request").ok_or("missing request")?;
        let name = request.get("method").ok_or("missing method")?;
        let params = request.get("params").ok_or("missing params")?;
        let id = request.get("id").ok_or("missing id")?;
        let encoded = call("rpcRequest", &[name.clone(), params.clone(), id.clone()])?;
        assert_eq!(&encoded, request);
        let body = encoded.to_string();
        let request_body: Vec<u8> = body.as_bytes().to_owned();
        let stream = fixture.get("stream").is_some_and(|v| v == true);
        let server = tokio::spawn(serve(listener, body, wire, stream));
        let host = TokioHost::new()?;
        let signal = AbortSignal::default();
        let response = host
            .fetch(
                HttpRequest {
                    url,
                    method: "POST".into(),
                    headers: vec![],
                    body: Some(request_body),
                },
                &signal,
            )
            .await?;
        let mut body = response.body.ok_or("missing response body")?;
        let mut bytes = Vec::new();
        while let Some(chunk) = body.next_chunk().await? {
            bytes.extend(chunk);
        }
        server.await??;
        let text = std::str::from_utf8(&bytes)?;
        let envelope = if stream {
            let batch = Sse::default().push(text, true);
            batch
                .get("events")
                .and_then(|events| events.get(0))
                .and_then(Value::as_str)
                .ok_or("no event")?
                .to_owned()
        } else {
            text.to_owned()
        };
        let args = [Value::String(envelope), id.clone(), name.clone(), Value::Bool(stream)];
        let decoded = call("rpcDecode", &args)?;
        let expected = fixture.get("response").and_then(|value| value.get("result"));
        assert_eq!(decoded.get("result"), expected);
        Ok(())
    }
    async fn serve(listener: TcpListener, body: String, wire: String, stream: bool) -> std::io::Result<()> {
        let (mut socket, _) = listener.accept().await?;
        let mut headers = Vec::new();
        while !headers.ends_with(b"\r\n\r\n") {
            headers.push(socket.read_u8().await?);
        }
        let mut received = vec![0; body.len()];
        socket.read_exact(&mut received).await?;
        assert_eq!(received, body.as_bytes());
        let media_type = if stream {
            "text/event-stream"
        } else {
            "application/json"
        };
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {media_type}\r\nContent-Length: {}\r\n\r\n",
            wire.len()
        );
        socket.write_all(headers.as_bytes()).await?;
        socket.write_all(wire.as_bytes()).await
    }
}

#[tokio::test(flavor = "current_thread")]
async fn quickjs_worker_plan_replays_typescript() -> TestResult {
    use serde_json::json;

    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/code-mode/quickjs-worker.json"
    ))?;
    for fixture in records {
        let mode = fixture.get("mode").ok_or("QuickJS fixture mode is required")?;
        let options = code_mode::call("quickJsOptions", std::slice::from_ref(mode))?;
        assert_eq!(options.get("mode"), Some(mode));
        let over_budget = code_mode::call(
            "quickJsPlan",
            &[json!("return 123"), json!({"maxSourceBytes": 4}), mode.clone()],
        )?;
        assert!(over_budget.is_null());
        let expected = fixture.get("result").ok_or("QuickJS fixture result is required")?;
        let reply = expected.clone();
        let host = TokioHost::new()?.with_callback("executeProgram", async move |_, _| Ok(reply.clone()));
        let result = code_mode::run(&host, json!({"engine": "quickjs"}), &AbortSignal::default()).await?;
        assert_eq!(&result, expected);
    }
    Ok(())
}
