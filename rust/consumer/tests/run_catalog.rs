//! Source callbacks precede model admission and stay pinned through all steps of the invocation.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Runtime, TOOL_SOURCE_API_VERSION, ToolCatalogSnapshot, ToolSource,
    observability::LogLevel, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
type Test = Result<(), Box<dyn std::error::Error>>;
type Calls = Arc<Mutex<Vec<String>>>;

fn add(calls: &Calls, label: String) -> Result<(), Error> {
    calls.lock().map_err(|_| Error::host("calls"))?.push(label);
    Ok(())
}

fn remote(calls: Calls, revision: Arc<AtomicUsize>) -> Result<ToolSource, Error> {
    ToolSource::new("remote", move |options| {
        let pinned = format!("r{}", revision.load(Ordering::SeqCst));
        let logged = options.logger.log(LogLevel::Info, "reading tools");
        assert!(matches!(logged, Ok(None)));
        add(
            &calls,
            format!("{pinned}/{}/{}", options.signal.reason().is_some(), logged.is_ok()),
        )?;
        let capture = calls.clone();
        Ok(ToolCatalogSnapshot::new(&pinned).tool(tool(
            "update",
            "Update",
            json!({"type":"object"}),
            move |_: Value, _| {
                let (log, label) = (capture.clone(), pinned.clone());
                async move {
                    add(&log, label)?;
                    Ok(1)
                }
            },
        )))
    })
}

fn chunks(step: usize) -> Vec<Chunk> {
    let mut result = if matches!(step, 1 | 3) {
        vec![Chunk::tool_call(0, step.to_string(), "update", json!({}))]
    } else {
        vec![Chunk::text_start(0), Chunk::delta(0, "ok"), Chunk::text_end(0, "ok")]
    };
    result.push(Chunk::usage(5, 2));
    result.push(Chunk::Finish(if matches!(step, 1 | 3) {
        Finish::ToolCalls
    } else {
        Finish::Stop
    }));
    result
}

async fn lead_tools(progressive: bool) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    use ai_agent_sdk::{Team, skills::Skill, team::TeamOptions};
    let log = Arc::new(Mutex::new(Vec::new()));
    let capture = log.clone();
    let lead = Agent::builder("lead")
        .instructions("Lead.")
        .model("p", "gpt-6-luna")
        .tool(tool("read", "Read", json!({"type":"object"}), |_: Value, _| async {
            Ok(1)
        }))
        .skill(Skill::new("edit", "Edit text", "Check."))
        .build()?
        .session()
        .model_provider("p", move |r: ModelRequest| {
            let tools = r.tools.iter().map(|t| t.name.clone()).collect();
            *capture.lock().unwrap_or_else(|e| e.into_inner()) = tools;
            stream::iter(chunks(2).into_iter().map(Ok))
        });
    let worker = Agent::builder("worker")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", |_: ModelRequest| stream::iter(chunks(2).into_iter().map(Ok)));
    let team = Team::builder(lead, worker)
        .options(TeamOptions {
            progressive_tool_disclosure: Some(progressive),
            ..Default::default()
        })
        .open()?;
    team.run("hi").await?;
    team.close().await?;
    let tools = log.lock().map_err(|_| "tools")?.clone();
    Ok(tools)
}

fn failure<T>(result: Result<T, Error>) -> Result<Value, Box<dyn std::error::Error>> {
    match result {
        Err(Error::Tool { code, message }) => Ok(json!([code, message])),
        Err(other) => Err(other.into()),
        Ok(_) => Err("expected catalog refusal".into()),
    }
}

async fn refused_sources(
    agent: &ai_agent_sdk::RuntimeAgent,
    known: ToolSource,
) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    let mut errors = vec![failure(agent.session().tool_sources([known]).open())?];
    let broken = ToolSource::new("bad", |_| Err(Error::host("source failed")))?;
    let invalid = ToolSource::new("bad", |_| Ok(ToolCatalogSnapshot::new("")))?;
    let duplicate = ToolSource::new("bad", |_| {
        let conflict = tool("update", "Update", json!({"type":"object"}), |_: Value, _| async {
            Ok(1)
        });
        Ok(ToolCatalogSnapshot::new("next").tool(conflict))
    })?;
    for source in [broken, invalid, duplicate] {
        let mut session = agent.session().tool_sources([source]).open()?;
        errors.push(failure(session.run("probe").await)?);
        session.close().await?;
    }
    Ok(errors)
}

#[tokio::test]
async fn sources_pinned_per_invocation_and_reported_in_registration_order() -> Test {
    let revision = Arc::new(AtomicUsize::new(1));
    let calls = Calls::default();
    let first = remote(calls.clone(), revision.clone())?;
    assert_eq!(first.api_version(), TOOL_SOURCE_API_VERSION);
    let identity = json!([first.kind(), first.api_version(), first.id()]);
    let local = calls.clone();
    let second = ToolSource::new("session", move |_| {
        add(&local, "local".into())?;
        Ok(ToolCatalogSnapshot::new("current").tool(tool(
            "read",
            "Read",
            json!({"type":"object"}),
            |_: Value, _| async { Ok(1) },
        )))
    })?;
    let edit = revision.clone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let capture = requests.clone();
    let runtime = Runtime::builder()
        .model_provider("p", move |r: ModelRequest| {
            let mut log = capture.lock().unwrap_or_else(|e| e.into_inner());
            log.push(r.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>());
            edit.store(9, Ordering::SeqCst);
            stream::iter(chunks(log.len()).into_iter().map(Ok))
        })
        .default_model("p", "gpt-6-luna")
        .build()?;
    let agent = runtime.agent(
        Agent::builder("desk")
            .instructions("Use the tools.")
            .tool_sources([first.clone()]),
    )?;
    let mut session = agent.session().tool_sources([second]).open()?;
    let a = session.run("a").await?;
    revision.store(2, Ordering::SeqCst);
    let b = session.run("b").await?;
    session.close().await?;
    let calls = calls.lock().map_err(|_| "calls")?.clone();
    let failures = refused_sources(&agent, first).await?;
    runtime.close(Duration::from_secs(1)).await;
    let requests = requests.lock().map_err(|_| "requests")?.clone();
    let leads = [lead_tools(true).await?, lead_tools(false).await?];
    let observed = json!({"failures":failures,"leads":leads,"identity":identity,"requests":requests,"calls":calls,
        "references":[a.report.tool_source_snapshots,b.report.tool_source_snapshots]});
    assert_eq!(
        observed,
        serde_json::from_str::<Value>(include_str!("run_catalog.json"))?
    );
    Ok(())
}
