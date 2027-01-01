//! Public team controls on independently configured sessions.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, ModelRequest,
    team::{AgentMessageRecord, AgentTeam, DefinedAgentTeamMember, Delivery},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<ModelRequest>>>;

fn answer(text: &str) -> Vec<Chunk> {
    vec![Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)]
}

fn step(n: usize) -> Vec<Chunk> {
    let (name, args) = match n {
        1 => ("list_agents", json!({})),
        2 => ("send_message", json!({"target":"auditor","message":"Background"})),
        3 => ("followup_task", json!({"target":"auditor","message":"Inspect"})),
        4 => ("wait_agents", json!({"targets":["auditor"]})),
        5 => ("get_agent_result", json!({"target":"auditor"})),
        _ => return answer("done"),
    };
    vec![Chunk::tool_call(0, name, name, args), Chunk::Finish(Finish::ToolCalls)]
}

fn member(name: &'static str, log: Log) -> Result<DefinedAgentTeamMember, Error> {
    let agent = Agent::builder(name)
        .model("offline", "gpt-6-luna")
        .instructions(format!("Private {name}"))
        .compaction(None)
        .build()?;
    let session = agent.session().model_provider("offline", move |request: ModelRequest| {
        let n = log.lock().map_or(0, |mut entries| {
            entries.push(request);
            entries.len()
        });
        let chunks = match (name, n) {
            ("author", _) => step(n),
            (_, 1) => answer("checked"),
            _ => answer("next"),
        };
        futures_util::stream::iter(chunks.into_iter().map(Ok))
    });
    Ok(DefinedAgentTeamMember::new(session).conversation_id(format!("{name}-chat")))
}

fn normalize(mut text: String, messages: &[AgentMessageRecord]) -> String {
    for (i, record) in messages.iter().enumerate() {
        text = text.replace(&record.id, &format!("id-{i}"));
    }
    let key = "\"waitedMs\": ";
    if let Some((before, after)) = text.split_once(key) {
        let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        return format!("{before}{key}0{rest}");
    }
    text
}

fn fields(request: &ModelRequest, messages: &[AgentMessageRecord]) -> Vec<String> {
    let mut texts = Vec::new();
    for block in request.messages.iter().flat_map(|message| message.blocks()) {
        match block {
            Content::Text(s) => texts.push(s.to_owned()),
            Content::ToolResult { blocks, .. } => texts.extend(
                blocks
                    .iter()
                    .filter_map(|block| block.fields.get("text")?.as_str().map(str::to_owned)),
            ),
            _ => (),
        }
    }
    texts.into_iter().map(|text| normalize(text, messages)).collect()
}

#[tokio::test]
async fn quiet_context_wake_and_wait_run_on_persistent_sessions() -> Test {
    let author = Log::default();
    let auditor = Log::default();
    let team = AgentTeam::new("desk")?;
    let defined = team
        .define([member("author", author.clone())?, member("auditor", auditor.clone())?])
        .open()
        .await?;
    let first = defined.run("author", "ask").await?;
    let second = defined.run("auditor", "also").await?;
    let messages = team.messages().await;
    let members = team
        .snapshot()
        .await?
        .members
        .into_iter()
        .map(|m| json!([m.name, m.status, m.runs, m.model_calls]))
        .collect::<Vec<_>>();
    team.close().await?;
    let [quiet, wake] = messages.as_slice() else {
        return Err("expected two independent deliveries".into());
    };
    assert_ne!(quiet.id, wake.id);
    let events = messages
        .iter()
        .map(|m| {
            let mode = match m.delivery {
                Delivery::Quiet => "quiet",
                Delivery::Wake => "wakeup",
            };
            json!([m.sender, m.target, mode])
        })
        .collect::<Vec<_>>();
    let worker = auditor.lock().map_err(|_| "peer")?;
    let lead = author.lock().map_err(|_| "author")?;
    let tools = worker
        .first()
        .ok_or("no peer request")?
        .tools
        .iter()
        .map(|t| &t.name)
        .collect::<Vec<_>>();
    let results = fields(lead.last().ok_or("no lead request")?, &messages);
    let actual = json!({
        "replies":[first.text,second.text],"tools":tools,"members":members,"events":events,
        "results":results.into_iter().skip(1).collect::<Vec<_>>(),
        "inputs":worker.iter().map(|request|fields(request,&messages)).collect::<Vec<_>>()
    });
    let expected: Value = serde_json::from_str(include_str!("team_defined_mail.json"))?;
    assert_eq!(actual, expected);
    Ok(())
}

#[path = "team_defined_mail/activation.rs"]
mod activation;

#[path = "team_defined_mail/receipt.rs"]
mod receipt;

#[path = "team_defined_mail/ports.rs"]
mod ports;

#[path = "team_defined_mail/port.rs"]
mod port;

#[path = "team_defined_mail/foreign.rs"]
mod foreign;
