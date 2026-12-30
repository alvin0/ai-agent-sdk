//! Refusal and resumption with a non-model executor.
use super::{
    A2aError, AgentExecutor, AgentServer, InMemoryTaskStore, TaskContext, TaskPublisher, TaskState, Test, card,
    fixture, http, message, send,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

struct Ask(Arc<Mutex<Vec<Value>>>);
impl AgentExecutor for Ask {
    async fn execute(&self, ctx: &TaskContext, out: &TaskPublisher<'_>) -> Result<(), A2aError> {
        if ctx.task.context_id == "failure" {
            return Err(A2aError("fixture executor refused work".into()));
        }
        let prev = ctx.previous.as_ref().map(|t| t.state.number());
        let row = json!([prev, ctx.input.message_id, ctx.task.context_id]);
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(row);
        out.publish(&ctx.task).await?;
        let mut task = ctx.task.clone();
        if prev.is_some() {
            task.complete("peer", "done")?
        } else {
            task.state = TaskState::InputRequired;
        }
        out.publish(&task).await
    }
}
#[tokio::test]
async fn an_input_required_task_resumes_with_the_same_id() -> Test {
    let prior = Arc::new(Mutex::new(Vec::new()));
    let server = AgentServer::from_executor(card()?, Ask(prior.clone()), InMemoryTaskStore::default());
    let first = http(&server, &send(json!({}))).await?;
    let id = first.pointer("/result/task/id").ok_or("task")?;
    let mut next = message();
    let fields = next.as_object_mut().ok_or("message")?;
    fields.insert("taskId".into(), id.clone());
    fields.insert("messageId".into(), json!("more"));
    let second = http(&server, &send(json!({"message":next}))).await?;
    let same = second.pointer("/result/task/id") == Some(id);
    let failure = send(
        json!({"message":{"messageId":"m","contextId":"failure","role":"ROLE_USER",
        "parts":[{"text":"hello"}]}}),
    );
    let failed = http(&server, &failure).await?;
    let states = [&first, &second, &failed].map(|p| p.pointer("/result/task/status/state"));
    let result = json!({"same":same,"states":states,"prior":*prior.lock().map_err(|_|"prior")?,
        "message":failed.pointer("/result/task/status/message/parts/0/text")});
    assert_eq!(Some(&result), fixture()?.get("continuation"));
    Ok(())
}
#[tokio::test(start_paused = true)]
async fn application_timeout_settles_before_the_next_call() -> Test {
    let mut options = super::ServerOptions::default();
    options.task_timeout_ms = 50;
    let peer = AgentServer::from_executor(card()?, super::Custom(Arc::default()), InMemoryTaskStore::default())
        .with_options(options)?;
    for (id, expected) in [("wait", TaskState::Failed), ("resume", TaskState::Completed)] {
        let request = send(
            json!({"message":{"messageId":id,"contextId":"thread","role":"ROLE_USER",
            "parts":[{"text":"work"}]}}),
        );
        let reply = http(&peer, &request).await?;
        assert_eq!(reply.pointer("/result/task/status/state"), Some(&json!(expected)));
    }
    Ok(())
}
