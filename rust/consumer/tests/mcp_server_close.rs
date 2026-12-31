//! Drain, failure, timeout and aborted close on owned standard streams.
use ai_agent_sdk::{
    Cancel,
    mcp::{McpHandler, McpServerOptions, McpStdioServer},
};
use serde_json::{Value, json};
use std::{
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncWrite, AsyncWriteExt, BufReader},
    sync::Notify,
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Sink {
    mode: &'static str,
    entered: Arc<Notify>,
}
impl AsyncWrite for Sink {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, data: &[u8]) -> Poll<std::io::Result<usize>> {
        self.entered.notify_one();
        match self.mode {
            "timeout" | "abort" => Poll::Pending,
            _ => Poll::Ready(Ok(data.len())),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.mode == "failed" {
            return Poll::Ready(Err(std::io::Error::other("private cleanup error")));
        }
        Poll::Ready(Ok(()))
    }
}
async fn observe(mode: &'static str) -> Test<Value> {
    let (mut source, reader) = tokio::io::duplex(256);
    let entered = Arc::new(Notify::new());
    let closed = Arc::new(AtomicU32::new(0));
    let sink = Sink {
        mode,
        entered: entered.clone(),
    };
    let logs = Arc::new(Mutex::new(Vec::new()));
    let events = logs.clone();
    let handler = McpHandler::new(McpServerOptions::new("host", "1"));
    let handle = McpStdioServer::new(handler)
        .close_timeout(Duration::from_millis(25))?
        .on_evidence(move |event| {
            let row = json!(event);
            assert_eq!(row.get("integrationFamily"), Some(&json!("mcp-stdio-server")));
            let fields = ["integrationOperation", "kind", "status", "errorCode"];
            events
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(json!(fields.map(|name| row.get(name))));
        })
        .serve(BufReader::new(reader), sink);
    if mode != "failed" {
        source
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n")
            .await?;
        entered.notified().await;
    }
    let signal = Cancel::new();
    if mode == "abort" {
        signal.cancel("stop");
    }
    let first = handle
        .close_with(&signal, || {
            closed.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Ok(()))
        })
        .await;
    let repeated = handle.close(&Cancel::new()).await;
    let same = std::ptr::eq(first, repeated);
    let evidence = logs.lock().map_err(|_| "log")?;
    Ok(json!({"first":first,"same":same,"count":closed.load(Ordering::SeqCst),"evidence":*evidence}))
}
#[tokio::test(start_paused = true)]
async fn repeated_shutdown_preserves_drain_and_failure_evidence() -> Test {
    let reference: Value = serde_json::from_str(include_str!("mcp_server_close.json"))?;
    for mode in ["ok", "failed", "timeout", "abort"] {
        assert_eq!(Some(&observe(mode).await?), reference.get(mode), "{mode}");
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn borrowed_streams_do_not_wait_forever_for_a_peer() -> Test {
    for mode in ["read", "write"] {
        let mut options = McpServerOptions::new("host", "1");
        options.operation_timeout_ms = 30;
        let handler = McpHandler::new(options);
        let (mut source, reader) = tokio::io::duplex(256);
        if mode == "read" {
            // An idle server has no deadline. An unfinished frame does.
            source.write_all(b"{").await?;
        }
        if mode == "write" {
            source
                .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n")
                .await?;
        }
        let sink = Sink {
            mode: "timeout",
            entered: Arc::default(),
        };
        let work = ai_agent_sdk::mcp::serve_stdio(handler, BufReader::new(reader), sink, Cancel::new());
        let error = tokio::time::timeout(Duration::from_secs(1), work)
            .await?
            .err()
            .ok_or("missing timeout")?;
        assert_eq!(error.message, format!("MCP stdio {mode} timed out"));
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn close_counts_both_the_active_writer_and_its_waiter() -> Test {
    let (mut source, reader) = tokio::io::duplex(256);
    let sink = Sink {
        mode: "timeout",
        entered: Arc::default(),
    };
    let handler = McpHandler::new(McpServerOptions::new("host", "1"));
    let started = Arc::new(Notify::new());
    let notify = started.clone();
    let count = AtomicU32::new(0);
    let handle = McpStdioServer::new(handler)
        .close_timeout(Duration::from_millis(25))?
        .on_evidence(move |_| {
            if count.fetch_add(1, Ordering::SeqCst) == 1 {
                notify.notify_one();
            }
        })
        .serve(BufReader::new(reader), sink);
    for id in [1, 2] {
        let ping = json!({"jsonrpc":"2.0","method":"ping","id":id});
        source.write_all(format!("{ping}\n").as_bytes()).await?;
    }
    tokio::time::timeout(Duration::from_secs(1), started.notified()).await?;
    let report = handle.close(&Cancel::new()).await;
    assert!(report.deadline_reached);
    assert_eq!(report.unsettled_requests, 2);
    Ok(())
}
