//! A real team mailbox reaches a second agent over loopback HTTP.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Error, Finish, ModelRequest, Runtime, Team,
    a2a::{
        AgentCard, AgentLink, AgentServer, HttpRequest, HttpResponse, InMemoryTaskStore, LinkOptions, ReadFuture,
        ResponseBody, ServerCallContext, ServerOptions, Task, TaskState, TaskStore,
    },
    model_stream,
    observability::{BusOptions, LogLevel, MemoryObservationExporter, ObservationBus},
    team::{Delivery, LinkAgentOptions, MailboxOptions, SendMessageOptions, TeamOptions},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    sync::{Notify, Semaphore},
    time::{Instant, timeout},
};

#[path = "provider_peer/read.rs"]
mod peer;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

async fn serve(
    listener: &TcpListener,
    server: &AgentServer<InMemoryTaskStore>,
    store: &InMemoryTaskStore,
) -> Test<(Value, Task)> {
    let (mut socket, _) = listener.accept().await?;
    let call = peer::request(&mut socket).await?;
    assert_eq!(call.path, "/rpc");
    assert_eq!(
        call.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    assert_eq!(call.body.get("method"), Some(&json!("SendMessage")));
    let message = call.body.pointer("/params/message").ok_or("message")?;
    let owner = ServerCallContext::authenticated("org", "lead");
    let request = HttpRequest {
        method: "POST".into(),
        url: call.path,
        headers: call.headers.into_iter().collect(),
        body: Some(serde_json::to_vec(&call.body)?),
    };
    let mut response = server.handle_http(&owner, request).await?;
    assert_eq!(response.status, 200);
    let raw = response.body.next_chunk().await?.ok_or("no response")?;
    assert!(response.body.next_chunk().await?.is_none());
    let task = stored_task(store, &owner, &raw).await?;
    assert!(server.task_store().load(&task.id, &owner).await?.is_some());
    write_reply(&mut socket, &raw).await?;
    Ok((message.clone(), task))
}

async fn write_reply(socket: &mut tokio::net::TcpStream, raw: &[u8]) -> Test {
    let headers = format!(
        "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        raw.len()
    );
    socket.write_all(headers.as_bytes()).await?;
    socket.write_all(raw).await?;
    socket.shutdown().await?;
    Ok(())
}

async fn stored_task(store: &InMemoryTaskStore, owner: &ServerCallContext, raw: &[u8]) -> Test<Task> {
    let value: Value = serde_json::from_slice(raw)?;
    let id = value.pointer("/result/task/id").and_then(Value::as_str).ok_or("task")?;
    let task = store.load(id, owner).await?.ok_or("missing persisted task")?;
    assert_eq!(value.pointer("/result/task/status/state"), Some(&json!(task.state)));
    Ok(task)
}

fn logs(sink: &MemoryObservationExporter, message_id: &str) -> Test<Vec<Value>> {
    let events = sink.events()?;
    let mut rows = vec![];
    for fields in events.iter().filter_map(|event| event.data.get("fields")) {
        if fields.get("integrationFamily") == Some(&json!("a2a-client-link")) {
            assert_eq!(fields.get("messageId"), Some(&json!(message_id)));
            let keys = ["teamId", "member", "integrationOperation", "kind", "status"];
            rows.push(json!(keys.map(|key| fields.get(key))));
        }
    }
    Ok(rows)
}

fn options() -> LinkOptions {
    let mut opts = LinkOptions::new("");
    opts.streaming = Some(false);
    opts
}

fn agent(id: &str) -> Result<Agent, Error> {
    Agent::builder(id)
        .model("offline", "test")
        .instructions("Test only")
        .build()
}

async fn exchange(limit: u32) -> Test<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let card = AgentCard::new("peer", &format!("http://{}/rpc", listener.local_addr()?))?;
    let link = AgentLink::builder(options()).agent_card(card.clone()).connect().await?;
    let sink = MemoryObservationExporter::default();
    let mut logging = BusOptions::default();
    logging.minimum_log_level = LogLevel::Trace;
    let bus = ObservationBus::new(logging, sink.clone())?;
    let runtime = Runtime::builder()
        .logger(bus.logger())
        .model_provider("offline", |_: ModelRequest| {
            model_stream([Chunk::text_end(0, "echo work"), Chunk::Finish(Finish::Stop)])
        })
        .build()?;
    let lead = agent("lead")?;
    let team = Team::from_lead(runtime.session(&lead)).id("linked").open()?;
    team.link_agent(LinkAgentOptions::new("remote", link)).await?;
    let mut options = ServerOptions::default();
    options.max_output_bytes = limit;
    let store = InMemoryTaskStore::default();
    let server = AgentServer::new(card, runtime.clone(), agent("peer")?, store.clone()).with_options(options)?;
    let (row, captured) = tokio::join!(
        team.send_message(("lead", "remote"), "work", Delivery::Wake),
        serve(&listener, &server, &store)
    );
    let (message, task) = captured?;
    let row = row?;
    let state = if limit == 1 {
        TaskState::Failed
    } else {
        TaskState::Completed
    };
    assert_eq!(task.state, state);
    team.close().await?;
    runtime.close(Duration::from_secs(1)).await;
    bus.shutdown().await?;
    assert!(!row.message_id.is_empty());
    let mut result = row.result.ok_or("result")?;
    assert_eq!(result.task_id.as_ref(), Some(&task.id));
    assert_eq!(result.context_id, task.context_id);
    result.task_id = Some("TASK".into());
    result.context_id = "CONTEXT".into();
    let message: Value = serde_json::from_str(&message.to_string().replace(&row.message_id, "ID"))?;
    Ok(
        json!({"calls":[message],"status":row.status,"target":row.target,"result":result,
        "evidence":logs(&sink,&row.message_id)?}),
    )
}

#[tokio::test]
async fn remote_tasks_and_runtime_evidence_match_typescript() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("a2a_team.json"))?;
    for (case, limit) in [("ok", 2048), ("failed", 1)] {
        let actual = timeout(Duration::from_secs(5), exchange(limit)).await??;
        assert_eq!(Some(&actual), fixture.get(case));
    }
    Ok(())
}

#[derive(Clone)]
struct Held {
    entered: Arc<Notify>,
    released: Arc<Semaphore>,
    calls: Arc<Mutex<Vec<Value>>>,
}
impl ResponseBody for Held {
    fn next_chunk(&mut self) -> ReadFuture<'_, Option<Vec<u8>>> {
        self.entered.notify_one();
        Box::pin(std::future::pending())
    }
    fn cancel(&mut self) -> ReadFuture<'_, ()> {
        Box::pin(async {
            tokio::task::yield_now().await;
            self.released.add_permits(1);
            Ok(())
        })
    }
}

async fn blocked(body: Held) -> Test<Team> {
    let link = AgentLink::builder(options())
        .agent_card(AgentCard::new("peer", "https://peer.example/rpc")?)
        .fetch(move |request: HttpRequest| {
            let body = body.clone();
            async move {
                let packet: Value = serde_json::from_slice(request.body.as_deref().unwrap_or_default())?;
                let call = packet
                    .pointer("/params/message/parts/1/text")
                    .cloned()
                    .unwrap_or_default();
                body.calls.lock().unwrap_or_else(|e| e.into_inner()).push(call);
                Ok(HttpResponse {
                    status: 200,
                    headers: vec![],
                    body,
                })
            }
        })
        .connect()
        .await?;
    let lead = agent("lead")?;
    let session = lead.session().model_provider("offline", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "unused"), Chunk::Finish(Finish::Stop)])
    });
    let team = Team::from_lead(session)
        .id("linked")
        .options(TeamOptions {
            mailbox: MailboxOptions {
                operation_timeout_ms: Some(200),
                ..MailboxOptions::default()
            },
            ..TeamOptions::default()
        })
        .open()?;
    team.link_agent(LinkAgentOptions::new("remote", link)).await?;
    Ok(team)
}

async fn post(team: &Team, text: &str, cancel: Cancel) -> Value {
    let options = SendMessageOptions {
        delivery: Delivery::Wake,
        cancel,
    };
    match team.send_message_with_options(("lead", "remote"), text, options).await {
        Ok(row) => json!(row.status),
        Err(Error::Cancelled { reason }) => json!(reason),
        Err(Error::Tool { message, .. } | Error::Config { message }) => json!(message),
        Err(error) => json!(error.to_string()),
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_releases_bodies_and_the_deadline_includes_queue_time() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("a2a_team.json"))?;
    let body = Held {
        entered: Arc::new(Notify::new()),
        released: Arc::new(Semaphore::new(0)),
        calls: Arc::default(),
    };
    let team = blocked(body.clone()).await?;
    let signal = Cancel::new();
    let (first, queued) = tokio::join!(biased;post(&team,"first",signal.clone()),async {
        body.entered.notified().await;
        let started=Instant::now();
        let (result,())=tokio::join!(biased;post(&team,"queued",Cancel::new()),async{
            tokio::time::sleep(Duration::from_millis(120)).await;
            signal.cancel("stop");
        });
        assert!((200..300).contains(&started.elapsed().as_millis()));
        result
    });
    let retained = team.messages().await.len();
    team.close().await?;
    let permits = timeout(Duration::from_secs(1), body.released.acquire_many(2)).await??;
    permits.forget();
    assert_eq!(body.released.available_permits(), 0);
    let calls = body.calls.lock().map_err(|_| "calls")?;
    let actual = json!({"first":first,"queued":queued,"calls":*calls,"retained":retained});
    assert_eq!(Some(&actual), fixture.get("interrupted"));
    Ok(())
}
