//! The public team returns the same controls and instructions it installs on sessions.
use super::*;
use ai_agent_sdk::{
    AgentMode, Hook, HookData, HookEvent,
    team::{TeamRole, WorkerTeamTools},
};
type Hooks = Arc<Mutex<Vec<Value>>>;

fn profile(name: &str, requests: Log, hooks: &Hooks) -> Test<DefinedAgentTeamMember> {
    let mut session = Agent::builder("author")
        .model("offline", "gpt-6-luna")
        .instructions("Answer.")
        .mode(AgentMode::Basic)
        .compaction(None)
        .build()?
        .session()
        .model_provider("offline", move |request: ModelRequest| {
            requests.lock().unwrap_or_else(|e| e.into_inner()).push(request);
            futures_util::stream::iter(answer("ok").into_iter().map(Ok))
        });
    for event in [HookEvent::SubagentStart, HookEvent::SubagentStop] {
        let hooks = hooks.clone();
        session = session.lifecycle_hook(Hook::new(event), move |input| {
            let text = match input.data() {
                HookData::SubagentStart { task } => task.as_deref(),
                HookData::SubagentStop {
                    last_assistant_message, ..
                } => Some(last_assistant_message.as_str()),
                _ => None,
            };
            let row = json!([format!("{event:?}"), input.agent_id, input.agent_type, text]);
            hooks.lock().unwrap_or_else(|e| e.into_inner()).push(row);
            std::future::ready(Ok(Default::default()))
        });
    }
    Ok(DefinedAgentTeamMember::new(session)
        .name(name)
        .conversation_id(format!("{name}-chat"))
        .instructions(format!("Work as {name}.")))
}

#[tokio::test]
async fn attached_instructions_and_controls_match_the_model_requests() -> Test {
    let team = AgentTeam::new("desk")?;
    let log = Log::default();
    let hooks = Hooks::default();
    let mut controls = Vec::new();
    for (name, access) in [("lead", None), ("reader", Some(WorkerTeamTools::Reporting))] {
        let tools = team.tools_for(name, access)?;
        controls.push(tools.iter().map(|tool| tool.schema().name).collect::<Vec<_>>());
    }
    let group = team
        .define([
            profile("lead", log.clone(), &hooks)?,
            profile("reader", log.clone(), &hooks)?
                .reporting()
                .role(TeamRole::Peer)
                .agent_type("reviewer")
                .lifecycle_task("Read material."),
            profile("watch", log.clone(), &hooks)?.tools(false),
        ])
        .open()
        .await?;
    let mut prompts = Vec::new();
    for name in ["lead", "reader", "watch", "guest"] {
        prompts.push(team.instructions_for(name)?);
    }
    for name in ["lead", "reader", "watch"] {
        group.run(name, "check").await?;
    }
    team.send_message("lead", "reader", "second").await?;
    group.run("reader", ai_agent_sdk::UserInput::Pending).await?;
    team.detach("reader").await?;
    let detached = team.instructions_for("reader")?;
    team.send_message("lead", "watch", "update").await?;
    let before = team.messages().await.len();
    let events = Arc::new(Mutex::new(Vec::new()));
    let copy = events.clone();
    let _subscription = team.subscribe(move |event| {
        if let ai_agent_sdk::team::AgentTeamEvent::TeamDisposed(id) = event {
            copy.lock().unwrap_or_else(|e| e.into_inner()).push(id.clone());
        }
        Ok(())
    })?;
    team.close().await?;
    let after = team.messages().await.len();
    let disposed = events.lock().map_err(|_| "events")?.clone();
    let requests = projections(&log)?;
    let hooks = hooks.lock().map_err(|_| "hooks")?;
    let actual = json!({
        "hooks":*hooks,
        "prompts":prompts, "controls":controls, "requests":requests, "detached":detached,
        "before":before, "after":after, "disposed":disposed
    });
    let expected: Value = serde_json::from_str(include_str!("../team_member_ports.json"))?;
    assert_eq!(expected.get("local"), Some(&actual));
    Ok(())
}

fn projections(log: &Log) -> Test<Vec<Value>> {
    let requests = log
        .lock()
        .map_err(|_| "requests")?
        .iter()
        .map(|request| {
            let tools = request.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>();
            json!({"instructions":request.system,"tools":tools})
        })
        .collect::<Vec<_>>();
    Ok(requests)
}
