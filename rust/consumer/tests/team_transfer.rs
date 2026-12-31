//! A detached session keeps its row and no longer owes its former owner a SessionEnd receipt.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Hook, HookEvent, HookOutput, ModelRequest, Team, model_stream, team::Task,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<String>>>;

fn push(log: &Log, line: String) -> Result<(), Error> {
    log.lock().map_err(|_| Error::host("log"))?.push(line);
    Ok(())
}

fn open(observe: bool, log: Log) -> Test<Team> {
    let agent = Agent::builder("example")
        .model("offline", "gpt-6-luna")
        .compaction(None)
        .build()?;
    let session = || {
        agent.session().model_provider("offline", |_: ModelRequest| {
            model_stream([
                Chunk::Delta {
                    index: 0,
                    text: "reader 1".into(),
                },
                Chunk::Finish(Finish::Stop),
            ])
        })
    };
    let hooks = log.clone();
    let worker = session().lifecycle_hook(Hook::new(HookEvent::SessionEnd), move |_| {
        std::future::ready(push(&hooks, "end".into()).map(|()| HookOutput::default()))
    });
    let events = log.clone();
    let mut builder = Team::builder(session(), worker).on_worker_session_event(move |_, event| {
        std::future::ready(push(&events, format!("session.{}", event.kind())))
    });
    if observe {
        builder =
            builder.on_worker_event(move |_, event| std::future::ready(push(&log, format!("team.{}", event.kind()))));
    }
    Ok(builder.open()?)
}

async fn exercise(mode: &str) -> Test<Value> {
    let log = Log::default();
    let team = open(mode == "close", log.clone())?;
    let worker = team
        .spawn(Task {
            name: "reader".into(),
            task: "work".into(),
            ..Default::default()
        })
        .await?;
    worker.result().await?;
    match mode {
        "detach" => team.detach_worker(&worker).await?,
        "close" => team.close_worker(&worker).await?,
        "remove" => team.remove_worker(&worker).await?,
        _ => {}
    }
    team.close().await?;
    team.close().await?;
    let mut workers = Vec::new();
    for worker in team.workers().await {
        workers.push(json!([worker.name(), worker.is_closed().await]));
    }
    Ok(json!({"log":*log.lock().map_err(|_|"log")?, "workers":workers}))
}

#[tokio::test]
async fn transfer_skips_session_end_and_team_observer_replaces_the_session_observer() -> Test {
    let expected: Value = serde_json::from_str(include_str!("team_transfer.json"))?;
    for (mode, row) in expected.as_object().ok_or("fixture")? {
        if mode == "surface" {
            continue;
        }
        let workers = row
            .get("workers")
            .and_then(Value::as_array)
            .ok_or("workers")?
            .iter()
            .map(|item| json!([item.get(0), item.get(1) == Some(&json!("closed"))]))
            .collect::<Vec<_>>();
        assert_eq!(
            exercise(mode).await?,
            json!({"log":row.get("log"),"workers":workers}),
            "{mode}"
        );
    }
    Ok(())
}

fn launch(request: &ModelRequest) -> (bool, bool, Vec<[String; 2]>) {
    let selected = request
        .tools
        .iter()
        .map(|tool| [tool.name.clone(), tool.description.clone()])
        .collect();
    (
        request.system.contains("Work."),
        request.system.contains("Project-Delta"),
        selected,
    )
}

#[tokio::test]
async fn legacy_custom_team_surface_can_replace_the_prompt_and_a_builtin_control() -> Test {
    use ai_agent_sdk::{
        team::{ModelToolSurface, TeamOptions},
        tool,
    };
    let log = Log::default();
    let calls = log.clone();
    let send = tool(
        "send_message",
        "Special",
        json!({"type":"object"}),
        move |_: Value, _| {
            let logged = push(&calls, "executed".into());
            std::future::ready(logged.map(|()| "accepted"))
        },
    );
    let agent = Agent::builder("worker")
        .model("offline", "gpt-6-luna")
        .instructions("Work.")
        .build()?;
    let captured = Arc::new(Mutex::new(None));
    let first = captured.clone();
    let session = agent.session().model_provider("offline", move |request: ModelRequest| {
        if let Ok(mut row) = first.lock()
            && row.is_none()
        {
            *row = Some(launch(&request));
            return model_stream([
                Chunk::tool_call(0, "send", "send_message", json!({})),
                Chunk::Finish(Finish::ToolCalls),
            ]);
        }
        model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
    });
    let lead = agent
        .session()
        .model_provider("offline", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]));
    let send: Arc<dyn ai_agent_sdk::Tool> = Arc::new(send);
    let team = Team::builder(lead, session)
        .options(TeamOptions {
            model_tool_surface: ModelToolSurface::Legacy,
            ..Default::default()
        })
        .worker_surface("Project-Delta managed worker 'reader'", [send])
        .open()?;
    team.spawn(Task {
        name: "reader".into(),
        task: "work".into(),
        ..Default::default()
    })
    .await?
    .result()
    .await?;
    team.close().await?;
    let (own, prompt, selected) = captured.lock().map_err(|_| "input")?.take().ok_or("no input")?;
    let expected: Value = serde_json::from_str(include_str!("team_transfer.json"))?;
    let actual = json!({"log":*log.lock().map_err(|_|"log")?,"selected":selected,"own":own,"prompt":prompt});
    assert_eq!(Some(&actual), expected.get("surface"));
    Ok(())
}
