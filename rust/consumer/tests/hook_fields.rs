//! Hooks in a worker and a before-step projection, recorded through the public TypeScript SDK.
use ai_agent_sdk::{
    Agent, Chunk, Error, Event, Finish, History, HistoryWrite, Hook, HookEvent, HookFailurePolicy, HookOutput, Message,
    ModelRequest, Role, SessionBuilder, StepAction, model_stream,
    team::{AgentTeam, DefinedAgentTeamMember, TeamRole},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Vec<Value>>>>;

fn session(seen: Log) -> Test<SessionBuilder> {
    Ok(Agent::builder("author")
        .model("offline", "gpt-6-luna")
        .instructions("Answer.")
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let rows = request
                .messages
                .iter()
                .filter(|m| m.role() == Role::User)
                .map(|m| json!(m).pointer("/content/0/text").cloned().unwrap_or_default())
                .collect();
            seen.lock().unwrap_or_else(|e| e.into_inner()).push(rows);
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
        }))
}

fn messages(text: &str) -> Test<Vec<Arc<Message>>> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("id", text))?;
    Ok(history.messages().cloned().collect())
}

async fn projection() -> Test<Value> {
    let log = Log::default();
    let prefix = messages("prefix")?;
    let replacement = messages("replacement")?;
    let mut worker = session(log.clone())?
        .before_step(move |_| {
            let decision = StepAction::Project {
                prepend: prefix.clone(),
                messages: replacement.clone(),
            };
            std::future::ready(decision)
        })
        .open()?;
    worker.run("original").await?;
    worker.close().await?;
    Ok(json!(*log.lock().map_err(|_| "log")?))
}

async fn failure(name: Option<&str>) -> Test<String> {
    let mut hook = Hook::new(HookEvent::UserPromptSubmit).on_failure(HookFailurePolicy::Block);
    if let Some(id) = name {
        hook = hook.id(id);
    }
    let mut worker = session(Log::default())?
        .lifecycle_hook(hook, |_| async { Err(Error::host("application")) })
        .open()?;
    let Err(error) = worker.run("hi").await else {
        return Err("handler must refuse".into());
    };
    worker.close().await?;
    Ok(error.to_string())
}

async fn terminal() -> Test<Value> {
    use ai_agent_sdk::{ModelFailure, TurnEndDecision};
    use std::time::Duration;
    let records = Arc::new(Mutex::new(Vec::new()));
    let capture = records.clone();
    let mut session = Agent::builder("author")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| {
            let mut failure = ModelFailure::new("SERVER", "unavailable").with_retry_after(Duration::from_millis(400));
            failure.status = Some(503);
            failure.request_id = Some("req".into());
            model_stream([Chunk::Failure(failure)])
        })
        .on_turn_end(move |candidate| {
            let detail = candidate.failure();
            let row = detail.map(|failure| {
                json!({"kind":candidate.reason_kind(),"failure":{
                    "message":failure.message,"code":failure.code,"requestId":failure.request_id,
                    "status":failure.status,"providerRetryAfterMs":failure.provider_retry_after().map(|d|d.as_millis())
                }})
            });
            capture.lock().unwrap_or_else(|e| e.into_inner()).push(row);
            std::future::ready(TurnEndDecision::End)
        })
        .open()?;
    let error = session.run("hi").await;
    assert!(matches!(error, Err(Error::Model { status: Some(503), .. })));
    let id = session
        .last_outcome()
        .and_then(|item| item.failure())
        .and_then(|item| item.request_id.as_deref());
    assert_eq!(id, Some("req"));
    let log = records.lock().map_err(|_| "failure log")?;
    Ok(json!({"failures":*log}))
}

async fn worker() -> Test<Vec<Value>> {
    use HookEvent::{Stop, SubagentStart, SubagentStop, UserPromptSubmit};
    let team = AgentTeam::new("desk")?;
    let mut session = session(Log::default())?.hook_message_events(true);
    for event in [SubagentStart, SubagentStop, UserPromptSubmit, Stop] {
        session = session.lifecycle_hook(Hook::new(event), |_| async {
            Ok(HookOutput::default().system_message("notice"))
        });
    }
    let peer = DefinedAgentTeamMember::new(session)
        .name("reader")
        .role(TeamRole::Peer)
        .conversation_id("review")
        .agent_type("reviewer")
        .lifecycle_task("Review.")
        .tools(false);
    let attached = team.attach(peer).await?;
    let mut run = attached.stream("check");
    let mut notices = Vec::new();
    while let Some(row) = run.next().await {
        let frame = row?;
        let kind = frame.kind();
        let Event::HookMessage(item) = frame else { continue };
        let mut value = json!({
            "type":kind,"agentId":item.agent_id,"agentType":item.agent_type,"runId":!item.run_id.is_empty(),
            "conversationId":item.conversation_id,"message":item.message,"hookEventName":item.hook_event_name.name(),
            "turn":item.turn,"step":item.step,
        });
        value.as_object_mut().ok_or("notice")?.retain(|_, v| !v.is_null());
        notices.push(value);
    }
    team.close().await?;
    Ok(notices)
}

#[tokio::test]
async fn worker_identity_projection_and_named_failures() -> Test {
    let actual = json!({"terminal":terminal().await?,"notices":worker().await?,"projection":projection().await?,
        "failures":[failure(None).await?,failure(Some("guard")).await?]});
    let expected: Value = serde_json::from_str(include_str!("hook_fields.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}
