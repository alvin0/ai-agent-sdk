//! Named, persistent sessions, shared and per-member registries, admission ordering and rollback.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, model_stream,
    team::{AgentTeam, DefinedAgentTeamMember, TeamRole, TeamSnapshot},
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

fn member(id: &str, model: &'static str, log: Log) -> Result<DefinedAgentTeamMember, Error> {
    let name = format!("own_{id}");
    let tool = tool(name.clone(), name, json!({"type":"object"}), |_: Value, _| async {
        Ok(1)
    });
    let agent = Agent::builder(id)
        .model("offline", "gpt-6-luna")
        .instructions(format!("Private {id}"))
        .tool(tool)
        .compaction(None)
        .build()?;
    let session = agent.session().model_provider("offline", move |request: ModelRequest| {
        let call = json!({
            "messages":request.messages.len(),
            "tools":request.tools.iter().map(|t| &t.name).collect::<Vec<_>>(),
            "private":request.system.contains("Private author"),
            "extra":request.system.contains("Explain what changed"),
        });
        let suffix = if let Ok(mut rows) = log.lock() {
            rows.push(call);
            if rows.len() == 1 { "one" } else { "two" }
        } else {
            "poisoned"
        };
        model_stream([
            Chunk::text_end(0, format!("{model}-{suffix}")),
            Chunk::Finish(Finish::Stop),
        ])
    });
    Ok(DefinedAgentTeamMember::new(session))
}

fn roster(snapshot: TeamSnapshot) -> Vec<Value> {
    snapshot
        .members
        .into_iter()
        .map(|row| {
            json!({
                "name":row.name,"role":row.role,"id":row.agent_id,"conversation":row.conversation_id,
                "attached":row.attached,"status":row.status,"calls":row.model_calls,"runs":row.runs
            })
        })
        .collect()
}

async fn connected(mode: &str) -> Test<Value> {
    let shared = Log::default();
    let isolated = Log::default();
    let mut author = member("author", "isolated", isolated.clone())?
        .name("writer")
        .conversation_id("author-chat")
        .tools(false);
    let mut editor = member("editor", "shared", shared.clone())?
        .collaboration_instructions("Explain what changed")
        .description("Reviewer");
    if mode == "late" {
        editor = editor.role(TeamRole::Lead);
    } else if mode == "peers" {
        editor = editor.role(TeamRole::Peer);
        author = author.role(TeamRole::Peer);
    }
    let team = AgentTeam::new("desk")?;
    let defined = team
        .define([author, editor])
        .conversation_id("shared-chat")
        .open()
        .await?;
    let opened = roster(team.snapshot().await?);
    let names = defined.session_names();
    let missing = defined
        .session("author")
        .err()
        .ok_or("agent id resolved as alias")?
        .to_string();
    let mut replies = Vec::new();
    for name in ["writer", "editor", "writer"] {
        replies.push(defined.run(name, "check").await?.text);
    }
    let settled = roster(team.snapshot().await?);
    team.close().await?;
    Ok(
        json!({"opened":opened,"names":names,"missing":missing,"replies":replies, "settled":settled,
        "shared":*shared.lock().map_err(|_|"log")?, "isolated":*isolated.lock().map_err(|_|"log")?}),
    )
}

async fn failed() -> Test<Value> {
    let x = || member("x", "unused", Log::default());
    let y = || member("y", "unused", Log::default());
    let team = AgentTeam::new("retry")?;
    let empty = team.define([]).open().await.err().ok_or("accepted empty")?;
    let leads = team
        .define([x()?.role(TeamRole::Lead), y()?.role(TeamRole::Lead)])
        .open()
        .await
        .err()
        .ok_or("accepted multiple leads")?;
    let blank = team
        .define([x()?.name("  ")])
        .open()
        .await
        .err()
        .ok_or("accepted blank")?;
    let duplicate = team
        .define([x()?, y()?, y()?.name("x")])
        .open()
        .await
        .err()
        .ok_or("accepted duplicate")?;
    let remaining = team.member_names().await?;
    let again = team.define([x()?, y()?]).open().await?;
    let reused = again.session_names();
    team.close().await?;
    Ok(json!({"empty":empty.to_string(),"leads":leads.to_string(),
        "blank":blank.to_string(),"duplicate":duplicate.to_string(),
        "remaining":remaining,"reused":reused}))
}

#[tokio::test]
async fn independent_members_and_rollback_match_the_typescript_graph() -> Test {
    assert_eq!(ai_agent_sdk::team::MANAGED_TEAM_FEATURES, &[("collaboration", true)]);
    let expected: Value = serde_json::from_str(include_str!("team_defined.json"))?;
    for mode in ["late", "implicit", "peers"] {
        assert_eq!(Some(&connected(mode).await?), expected.get(mode), "{mode}");
    }
    assert_eq!(Some(&failed().await?), expected.get("errors"));
    Ok(())
}
