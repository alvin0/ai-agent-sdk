//! Typed partial output, incremental artifacts, and bounded fan-out.
use super::{
    A2aError, AgentExecutor, AgentServer, HttpRequest, InMemoryTaskStore, Peer, TaskContext, TaskPublisher, TaskState,
    Test, Value, card, http, json, message, owner, packet, send,
};
use ai_agent_sdk::a2a::{
    AgentMessage, PartContent, SendMessage, ServerOptions, TaskArtifact, TaskEvent, TaskPart, TaskStream,
};
use std::sync::Arc;
use tokio::sync::Notify;

struct Partial(&'static str);
fn text(value: &str) -> Vec<TaskPart> {
    vec![TaskPart::new(PartContent::Text(value.into()), "text/plain")]
}
impl AgentExecutor for Partial {
    async fn execute(&self, c: &TaskContext, p: &TaskPublisher<'_>) -> Result<(), A2aError> {
        if self.0 == "empty" {
            return Ok(());
        }
        p.snapshot(&c.task).await?;
        let notice = AgentMessage {
            context_id: c.task.context_id.clone(),
            message_id: "notice".into(),
            parts: text("preparing"),
        };
        p.status(TaskState::Working, Some(notice)).await?;
        if matches!(self.0, "final" | "paused") {
            let state = if self.0 == "final" {
                TaskState::Completed
            } else {
                TaskState::InputRequired
            };
            p.status(
                state,
                Some(AgentMessage {
                    context_id: c.task.context_id.clone(),
                    message_id: "notice".into(),
                    parts: text("repeated"),
                }),
            )
            .await?;
            p.artifact(TaskArtifact::new("late", text("ignored")), false, true)
                .await?;
            return p.status(TaskState::Working, None).await;
        }
        if self.0 == "working" {
            return Ok(());
        }
        for (id, value, append, last) in [
            ("doc", "hello", false, false),
            ("image", "other", false, true),
            ("doc", " there", true, true),
        ] {
            let mut piece = TaskArtifact::new(id, text(value));
            piece.name = id.into();
            piece.description = "progress".into();
            p.artifact(piece, append, last).await?;
        }
        p.status(TaskState::Completed, None).await
    }
}
async fn stream(peer: &Peer) -> Test<Value> {
    let input = packet("SendStreamingMessage", json!({"message":message()}));
    let request = HttpRequest {
        method: "POST".into(),
        url: "/rpc".into(),
        headers: vec![],
        body: Some(serde_json::to_vec(&input)?),
    };
    let mut response = peer.handle_http(&owner(), request).await?;
    let mut events = vec![];
    while let Some(bytes) = response.body.next_chunk().await? {
        let text = std::str::from_utf8(&bytes)?.strip_prefix("data: ").ok_or("SSE")?;
        events.push(serde_json::from_str(text)?);
    }
    Ok(Value::Array(events))
}
fn normalize(value: &mut Value) {
    match value {
        Value::Array(v) => v.iter_mut().for_each(normalize),
        Value::Object(fields) => fields.iter_mut().for_each(|(key, v)| {
            if key == "taskId" || (key == "id" && v != "q") {
                *v = json!("TASK");
            } else {
                normalize(v);
            }
        }),
        _ => (),
    }
}
#[tokio::test]
async fn partial_results_and_artifact_events_match_the_recording() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("../a2a_executor.json"))?;
    for mode in ["empty", "working", "artifacts", "final", "paused"] {
        let peer = AgentServer::from_executor(card()?, Partial(mode), InMemoryTaskStore::default());
        let reply = http(&peer, &send(json!({}))).await?;
        if let Some(id) = reply.pointer("/result/task/id") {
            let saved = http(&peer, &packet("GetTask", json!({"id":id}))).await?;
            assert_eq!(saved.get("result"), reply.pointer("/result/task"));
        }
        let mut actual = json!({"reply":reply,"stream":stream(&peer).await?});
        normalize(&mut actual);
        assert_eq!(Some(&actual), fixture.get(mode), "{mode}");
    }
    Ok(())
}

struct Burst {
    release: Arc<Notify>,
    done: Arc<Notify>,
}
impl AgentExecutor for Burst {
    async fn execute(&self, c: &TaskContext, p: &TaskPublisher<'_>) -> Result<(), A2aError> {
        let mut task = c.task.clone();
        p.publish(&task).await?;
        self.release.notified().await;
        for n in 0..50 {
            task.state = TaskState::Working;
            task.parts = text(&n.to_string());
            p.publish(&task).await?;
        }
        task.state = TaskState::Completed;
        p.publish(&task).await?;
        self.done.notify_one();
        Ok(())
    }
}
async fn snapshot(stream: &mut TaskStream) -> Test<String> {
    let Some(TaskEvent::Snapshot(task)) = stream.next_event().await? else {
        return Err("snapshot".into());
    };
    Ok(task.id)
}
async fn read_burst(stream: &mut TaskStream) -> Test {
    for n in 0..50 {
        let Some(TaskEvent::Status(task)) = stream.next_event().await? else {
            return Err("working".into());
        };
        assert_eq!(task.state, TaskState::Working);
        assert_eq!(json!(task.parts), json!(text(&n.to_string())));
    }
    assert!(matches!(stream.next_event().await?, Some(TaskEvent::Artifact(_))));
    assert!(matches!(stream.next_event().await?,Some(TaskEvent::Status(t)) if t.state==TaskState::Completed));
    assert!(stream.next_event().await?.is_none());
    Ok(())
}
#[tokio::test]
async fn simultaneous_subscribers_can_start_reading_after_the_burst() -> Test {
    let release = Arc::new(Notify::new());
    let done = Arc::new(Notify::new());
    let burst = Burst {
        release: release.clone(),
        done: done.clone(),
    };
    let peer = AgentServer::from_executor(card()?, burst, InMemoryTaskStore::default());
    let input = SendMessage::text("", "worker", "peer", "text");
    let mut first = peer.send_message_stream(&owner(), input).await?;
    let id = snapshot(&mut first).await?;
    let mut later = peer.subscribe_to_task(&owner(), &id).await?;
    release.notify_one();
    done.notified().await;
    assert_eq!(snapshot(&mut later).await?, id);
    read_burst(&mut first).await?;
    read_burst(&mut later).await?;
    let mut bad = ServerOptions::default();
    bad.max_buffered_events = 0;
    assert!(peer.with_options(bad).is_err());
    Ok(())
}

#[tokio::test]
async fn overflow_is_visible_to_the_late_reader_only() -> Test {
    let mut options = ServerOptions::default();
    options.max_buffered_events = 2;
    let release = Arc::new(Notify::new());
    let done = Arc::new(Notify::new());
    let burst = Burst {
        release: release.clone(),
        done: done.clone(),
    };
    let peer = AgentServer::from_executor(card()?, burst, InMemoryTaskStore::default()).with_options(options)?;
    let input = SendMessage::text("", "worker", "peer", "text");
    let mut stream = peer.send_message_stream(&owner(), input).await?;
    let id = snapshot(&mut stream).await?;
    release.notify_one();
    done.notified().await;
    let error = stream.next_event().await.err().ok_or("missing lag error")?;
    assert!(error.to_string().contains("buffered event limit"));
    assert!(error.to_string().contains("max_buffered_events = 2"));
    assert!(stream.next_event().await?.is_none());
    let saved = http(&peer, &packet("GetTask", json!({"id":id}))).await?;
    assert_eq!(
        saved.pointer("/result/status/state"),
        Some(&json!(TaskState::Completed))
    );
    Ok(())
}
