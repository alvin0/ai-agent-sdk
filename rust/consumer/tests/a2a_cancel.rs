//! An application transport owns asynchronous response cleanup.
use ai_agent_sdk::{
    Cancel,
    a2a::{
        A2aError, AgentCard, AgentLink, HttpRequest, HttpResponse, LinkOptions, ReadFuture, ResponseBody, SendMessage,
    },
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<&'static str>>>;

struct Reader {
    mode: &'static str,
    calls: Log,
    stop: Cancel,
    data: Option<Vec<u8>>,
}

impl Reader {
    fn record(&self, action: &'static str) {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(action);
    }
}
impl ResponseBody for Reader {
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>> {
        Box::pin(async {
            if self.data.is_none() {
                return Ok(None);
            }
            self.record("read");
            if self.mode == "signal" {
                self.stop.cancel("caller stopped");
            }
            if matches!(self.mode, "signal" | "deadline") {
                return std::future::pending().await;
            }
            if self.mode == "between" {
                return Ok(self.data.take().map(|data| data.repeat(2)));
            }
            Ok(self.data.take())
        })
    }
    fn cancel(&mut self) -> ReadFuture<'_, ()> {
        Box::pin(async {
            tokio::task::yield_now().await;
            self.record("cancel");
            Ok(())
        })
    }
}

fn event(request: &HttpRequest) -> Result<Vec<u8>, A2aError> {
    let body: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default())?;
    let message = json!({"messageId":"reply","contextId":"ctx","role":"ROLE_AGENT","parts":[{"text":"response"}]});
    let event = json!({"id":body.get("id"),"jsonrpc":"2.0","result":{"message": message}});
    Ok(format!("data: {event}\n\n").into_bytes())
}

async fn trace(mode: &'static str) -> Test<Value> {
    let mut options = LinkOptions::new("");
    options.max_transport_bytes = if mode == "limit" { 1 } else { 65536 };
    options.timeout_ms = if mode == "deadline" { 40 } else { 1000 };
    let calls = Log::default();
    let signal = Cancel::new();
    let log = calls.clone();
    let stop = signal.clone();
    let observer = signal.clone();
    let seen = calls.clone();
    let mut link = AgentLink::builder(options)
        .on_stream_event(move |_| {
            if mode == "between" {
                seen.lock().unwrap_or_else(|e| e.into_inner()).push("event");
                observer.cancel("caller stopped");
            }
        })
        .agent_card(AgentCard::new("peer", "https://peer.example/rpc")?)
        .fetch(move |request| {
            let calls = log.clone();
            let stop = stop.clone();
            async move {
                let body = Reader {
                    mode,
                    calls,
                    stop,
                    data: Some(event(&request)?),
                };
                Ok(HttpResponse {
                    status: 200,
                    headers: vec![],
                    body,
                })
            }
        })
        .connect()
        .await?;
    let mut request = SendMessage::text("t", "a", "m", "x");
    request.sender_agent_id = Some("a".into());
    let result = link.send_with_signal(request, &signal).await;
    let calls = calls.lock().map_err(|_| "calls")?;
    Ok(match result {
        Ok(reply) => json!({"mode":mode,"calls":*calls,"text":reply.text}),
        Err(error) => json!({"mode":mode,"calls":*calls,"error":error.0}),
    })
}

#[tokio::test]
async fn interrupted_readers_are_cancelled_once_before_return() -> Test {
    let expected: Value = serde_json::from_str(include_str!("a2a_cancel.json"))?;
    let mut cases = Vec::new();
    for mode in ["signal", "deadline", "limit", "success", "between"] {
        cases.push(trace(mode).await?);
    }
    assert_eq!(expected, Value::Array(cases));
    Ok(())
}

#[tokio::test]
async fn transport_errors_cannot_impersonate_deadlines() -> Test {
    let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let log = calls.clone();
    let mut link = AgentLink::builder(LinkOptions::new(""))
        .agent_card(AgentCard::new("peer", "https://peer.example/rpc")?)
        .on_evidence(move |event| log.lock().unwrap_or_else(|e| e.into_inner()).push(json!(event)))
        .fetch(|_| {
            let error = A2aError("The operation was aborted due to timeout".into());
            std::future::ready(Err::<HttpResponse<std::collections::VecDeque<Vec<u8>>>, _>(error))
        })
        .connect()
        .await?;
    let error = link
        .send(SendMessage::text("t", "a", "m", "x"))
        .await
        .err()
        .ok_or("success")?;
    assert_eq!(error.0, "The operation was aborted due to timeout");
    let events = calls.lock().map_err(|_| "evidence")?;
    let statuses: Vec<_> = events.iter().filter_map(|e| e.get("status")).collect();
    assert_eq!(
        json!(statuses),
        json!(["success", "success", "error", "error", "error", "error"])
    );
    Ok(())
}
