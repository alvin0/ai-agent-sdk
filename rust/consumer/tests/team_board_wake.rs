//! Admission after a board notice uses the idle status, current slots and write scopes.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, Model, ModelRequest, ModelStream, Role, Team, model_stream,
    team::{CollaborationOptions, CreateCollaborationTask, Delivery, Limits, Task, TeamOptions},
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct State {
    log: Mutex<Vec<String>>,
    entered: Notify,
    resume: Notify,
}
fn brief(text: &str) -> Option<&str> {
    if text.starts_with("A2A message ") && text.ends_with(" from lead:") {
        return Some("from lead:");
    }
    (!text.is_empty() && !text.starts_with("<task-memory>")).then_some(text)
}

fn new_input(request: &ModelRequest) -> String {
    let mut added = Vec::new();
    for row in request.messages.iter() {
        if matches!(row.role(), Role::Assistant) {
            added.clear();
            continue;
        }
        for block in row.blocks() {
            if let Content::Text(text) = block {
                added.extend(brief(text));
            }
        }
    }
    added.join(" | ")
}

struct Inspect(Arc<State>, bool);
impl Model for Inspect {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let alpha = request.system.contains("managed worker 'alpha'");
        let name = if alpha { "alpha" } else { "beta" };
        let mut log = self.0.log.lock().unwrap_or_else(|e| e.into_inner());
        let n = log.iter().filter(|row| row.starts_with(name)).count() + 1;
        let latest = new_input(&request);
        log.push(format!("{name} {n}: {latest}"));
        if alpha && self.1 {
            return ModelStream::new(stream::iter([Err(Error::model("BROKEN", "broken"))]));
        }
        let state = self.0.clone();
        let wait = !alpha && !self.1 && n == 1;
        let first = stream::once(async move {
            if wait {
                state.entered.notify_one();
                state.resume.notified().await;
            }
            Ok(Chunk::text_end(0, "done"))
        });
        ModelStream::new(first.chain(model_stream([Chunk::Finish(Finish::Stop)])))
    }
}

fn team(state: Arc<State>, case: &str) -> Test<Team> {
    let a = Agent::builder("worker").model("p", "gpt-6-luna").build()?;
    let model = Inspect(state, case == "failed");
    let workers = if case == "occupied" { 1 } else { 2 };
    Ok(Team::from_lead(a.session().model_provider("p", model))
        .lead_name("lead")
        .limits(Limits {
            workers: Some(workers),
            ..Default::default()
        })
        .options(TeamOptions {
            collaboration: Some(CollaborationOptions::default()),
            ..Default::default()
        })
        .open()?)
}

fn task(name: &str, scope: bool) -> Task {
    Task {
        name: name.into(),
        task: "check".into(),
        writes: if scope { vec!["src".into()] } else { Vec::new() },
        ..Default::default()
    }
}

async fn create(team: &Team, id: &str) -> Test {
    team.board()
        .create("lead", CreateCollaborationTask::new(id, id))
        .await?;
    Ok(())
}

fn log(state: &State, from: usize) -> Value {
    let calls = state.log.lock().unwrap_or_else(|e| e.into_inner());
    json!(calls.iter().skip(from).collect::<Vec<_>>())
}

#[tokio::test]
async fn only_successful_idle_workers_are_offered_the_next_task() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_board_wake.json"))?;
    let state = Arc::new(State::default());
    let team = team(state.clone(), "failed")?;
    assert!(team.spawn(task("alpha", false)).await?.result().await.is_err());
    team.spawn(task("beta", false)).await?.result().await?;
    for id in ["one", "two"] {
        create(&team, id).await?;
        team.when_quiet().await?;
    }
    team.close().await?;
    assert_eq!(expected.pointer("/failed/after"), Some(&log(&state, 2)));
    Ok(())
}

#[tokio::test]
async fn a_refused_wake_keeps_the_notice_for_the_next_manual_request() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_board_wake.json"))?;
    for case in ["occupied", "scope"] {
        let state = Arc::new(State::default());
        let team = team(state.clone(), case)?;
        let first = team.spawn(task("alpha", case == "scope")).await?;
        first.result().await?;
        let _second = team.spawn(task("beta", case == "scope")).await?;
        tokio::time::timeout(std::time::Duration::from_secs(2), state.entered.notified()).await?;
        create(&team, "task").await?;
        state.resume.notify_one();
        team.when_quiet().await?;
        let at_rest = log(&state, 2);
        first.send("resume", Delivery::Wake).await?;
        team.when_quiet().await?;
        team.close().await?;
        assert_eq!(
            expected.get(case),
            Some(&json!({"atRest":at_rest,"manual":log(&state,2)}))
        );
    }
    Ok(())
}
