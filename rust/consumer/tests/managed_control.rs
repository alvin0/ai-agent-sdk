//! External settlements and steering through the managed team handle.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Team, model_stream,
    team::{AgentMemberOutcome, Task, TeamOptions, TeamSettlementStatus},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn fixture(field: &str) -> Test<Value> {
    let data: Value = serde_json::from_str(include_str!("managed_control.json"))?;
    data.get(field).cloned().ok_or_else(|| "missing fixture".into())
}

fn agent(name: &str) -> Result<Agent, ai_agent_sdk::Error> {
    Agent::builder(name)
        .instructions("Lead.")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()
}

fn idle(name: &str) -> Test<ai_agent_sdk::SessionBuilder> {
    Ok(agent(name)?
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream(answer())))
}

fn answer() -> [Chunk; 2] {
    [Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)]
}

async fn wait_for_release(count: usize, gate: Arc<Notify>, enter: Arc<Notify>) {
    if count == 1 {
        enter.notify_one();
        gate.notified().await;
    }
}

#[tokio::test]
async fn steering_while_the_first_answer_streams_and_joining_twice() -> Test {
    use futures_util::{StreamExt, stream};
    let waiting = Arc::new(Notify::new());
    let started = Arc::new(Notify::new());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (gate, enter, log) = (waiting.clone(), started.clone(), requests.clone());
    let lead = agent("lead")?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            let last = request
                .messages
                .iter()
                .flat_map(|m| m.blocks())
                .filter_map(|block| match block {
                    Content::Text(text) => Some(text),
                    _ => None,
                })
                .last()
                .unwrap_or_default();
            let count = {
                let mut rows = log.lock().unwrap_or_else(|error| error.into_inner());
                let count = rows.len() + 1;
                rows.push(format!("lead {count}: {last}"));
                count
            };
            let (gate, enter) = (gate.clone(), enter.clone());
            stream::once(async move {
                wait_for_release(count, gate, enter).await;
                model_stream(answer())
            })
            .flatten()
        });
    let team = Team::builder(lead, idle("worker")?).open()?;
    let admitted = team.steer("first").await?;
    started.notified().await;
    let next = team.steer("second").await?;
    let mut quiet = std::pin::pin!(team.when_quiet());
    let early = tokio::select! {biased;result=&mut quiet=>{result?;true},()=tokio::task::yield_now()=>false};
    waiting.notify_one();
    if !early {
        tokio::try_join!(quiet, team.when_quiet())?;
    }
    let status = team.member_status("lead").await?;
    team.close().await?;
    let log = requests.lock().map_err(|_| "history")?;
    let actual = json!({"admitted":admitted,"next":next,"early":early,"log":*log,"status":[status]});
    assert_eq!(actual, fixture("steering")?);
    Ok(())
}

async fn view(team: &Team) -> Test<Value> {
    let status = team.member_status("reader").await?;
    let outcome = team.member_outcome("reader").await?.ok_or("missing outcome")?;
    let mut value = json!({"status":status,"outcome":outcome});
    if let Some(error) = outcome.message() {
        value
            .as_object_mut()
            .ok_or("object")?
            .insert("error".into(), json!(error));
    }
    Ok(value)
}

#[tokio::test]
async fn typed_external_outcomes_replace_error_text_structured_data_and_status() -> Test {
    let worker = agent("worker")?
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream(answer()));
    let team = Team::builder(idle("lead")?, worker)
        .options(TeamOptions {
            auto_lead_coordination: Some(false),
            ..Default::default()
        })
        .open()?;
    team.spawn(Task {
        name: "reader".into(),
        task: "Check.".into(),
        ..Default::default()
    })
    .await?;
    team.when_quiet().await?;
    let error = AgentMemberOutcome::failed("expired")
        .with_text("partial")
        .with_status(TeamSettlementStatus::Timeout)
        .with_structured(json!({"step":2}));
    team.record_outcome("reader", error).await?;
    let failed = view(&team).await?;
    team.record_outcome(
        "reader",
        AgentMemberOutcome::completed("ok").with_structured(Value::Null),
    )
    .await?;
    let completed = view(&team).await?;
    team.close().await?;
    assert_eq!(json!({"failed":failed,"completed":completed}), fixture("outcomes")?);
    Ok(())
}

#[tokio::test]
async fn quiet_reports_a_failed_steering_wake() -> Test {
    use ai_agent_sdk::Error;
    let lead = agent("lead")?.session().model_provider("offline", |_: ModelRequest| {
        futures_util::stream::iter([Err::<Chunk, _>(Error::host("broken"))])
    });
    let team = Team::builder(lead, idle("worker")?).open()?;
    team.steer("go").await?;
    let result = team.when_quiet().await;
    team.close().await?;
    let text = match result {
        Ok(()) => "ok".to_owned(),
        Err(Error::Host { message, .. }) => message,
        Err(e) => e.to_string(),
    };
    assert_eq!(json!(text), fixture("failed")?);
    Ok(())
}

#[derive(Default)]
struct Wait {
    started: Notify,
    resumed: Notify,
    finish: Notify,
    input: Mutex<Vec<String>>,
}

fn instructions(req: &ModelRequest) -> Vec<String> {
    let mut lines = Vec::new();
    for block in req.messages.iter().flat_map(|m| m.blocks()) {
        match block {
            Content::Text("change") => lines.push("change".to_owned()),
            Content::ToolResult { blocks, .. } => lines.extend(
                blocks
                    .iter()
                    .filter_map(|b| b.fields.get("text")?.as_str())
                    .filter(|text| text.contains("interrupted"))
                    .map(|text| format!("= {text}")),
            ),
            _ => {}
        }
    }
    lines
}

fn parked(wait: &Arc<Wait>) -> Test<Team> {
    use ai_agent_sdk::team::{DelegationMode, ModelToolSurface};
    use futures_util::{StreamExt, stream};
    let events = wait.clone();
    let index = std::sync::atomic::AtomicUsize::new(0);
    let lead = agent("lead")?
        .session()
        .model_provider("offline", move |r: ModelRequest| {
            let n = index.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n == 0 {
                events.started.notify_one();
                return model_stream([
                    Chunk::tool_call(0, "w", "wait_agents", json!({"targets":["reader"]})),
                    Chunk::Finish(Finish::ToolCalls),
                ]);
            }
            if n == 1 {
                *events.input.lock().unwrap_or_else(|err| err.into_inner()) = instructions(&r);
                events.resumed.notify_one();
            }
            model_stream(answer())
        });
    let hold = wait.clone();
    let worker = agent("worker")?
        .session()
        .model_provider("offline", move |_: ModelRequest| {
            let hold = hold.clone();
            stream::once(async move {
                hold.finish.notified().await;
                model_stream(answer())
            })
            .flatten()
        });
    Ok(Team::builder(lead, worker)
        .options(TeamOptions {
            delegation_mode: DelegationMode::Proactive,
            model_tool_surface: ModelToolSurface::Lean,
            progressive_tool_disclosure: Some(false),
            ..Default::default()
        })
        .open()?)
}

#[tokio::test]
async fn steer_releases_a_parked_wait_before_the_worker_finishes() -> Test {
    use tokio::time::{Duration, sleep, timeout};
    let wait = Arc::new(Wait::default());
    let team = parked(&wait)?;
    team.spawn(Task {
        name: "reader".into(),
        task: "Review.".into(),
        ..Default::default()
    })
    .await?;
    let control = async {
        wait.started.notified().await;
        sleep(Duration::from_millis(20)).await;
        let admitted = team.steer("change").await?;
        let resumed = timeout(Duration::from_secs(2), wait.resumed.notified()).await;
        wait.finish.notify_one();
        resumed?;
        Ok::<_, Box<dyn std::error::Error>>(admitted)
    };
    let (result, admitted) = tokio::join!(team.run("start"), control);
    result?;
    team.when_quiet().await?;
    team.close().await?;
    let messages = wait.input.lock().map_err(|_| "inputs")?;
    assert_eq!(
        json!({"admitted":admitted?,"messages":*messages}),
        fixture("interrupted")?
    );
    Ok(())
}

#[tokio::test]
async fn independent_member_outcomes_match_the_managed_roster() -> Test {
    use ai_agent_sdk::team::{AgentTeam, DefinedAgentTeamMember};
    let team = AgentTeam::new("desk")?;
    team.define([DefinedAgentTeamMember::new(idle("review")?)])
        .open()
        .await?;
    let failed = AgentMemberOutcome::failed("late")
        .with_status(TeamSettlementStatus::Timeout)
        .with_text("partial");
    let completed = AgentMemberOutcome::completed("recovered").with_structured(Value::Null);
    let mut rows = Vec::new();
    for end in [failed, completed] {
        team.record_outcome("review", end).await?;
        let members = team.members().await?;
        let status = members.first().ok_or("missing member")?.status();
        let outcome = team.member_outcome("review").await?;
        rows.push(json!({"status":status,"outcome":outcome}));
    }
    team.close().await?;
    assert_eq!(json!(rows), fixture("attached")?);
    Ok(())
}

#[path = "managed_control/settlement.rs"]
mod settlement;

#[path = "managed_control/group.rs"]
mod group;

#[path = "managed_control/join.rs"]
mod join;
