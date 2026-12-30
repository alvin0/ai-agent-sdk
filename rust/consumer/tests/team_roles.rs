//! The same managed prompt, tool permissions and admission errors observed by a caller on 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Content, Error, Finish, Model, ModelRequest, ModelStream, Role, Team, model_stream,
    team::{DelegationMode, ModelToolSurface, SpawnContext, Task, TeamOptions, WorkerRole, WorkerTeamTools},
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Views = Arc<Mutex<Vec<Value>>>;

fn user_messages(request: &ModelRequest) -> Vec<String> {
    request
        .messages
        .iter()
        .filter(|m| matches!(m.role(), Role::User))
        .flat_map(|m| m.blocks())
        .filter_map(|b| match b {
            Content::Text(s) => Some(normalized(s)),
            _ => None,
        })
        .collect()
}

fn normalized(text: &str) -> String {
    if let Some(id) = text
        .strip_prefix("A2A message ")
        .and_then(|t| t.strip_suffix(" from lead:"))
    {
        assert_eq!(id.len(), 36);
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        return "A2A message <id> from lead:".into();
    }
    text.to_owned()
}

fn prompt(text: &str) -> String {
    let Some((_, tail)) = text.split_once("in team '") else {
        return text.to_owned();
    };
    let Some((id, _)) = tail.split_once('\'') else {
        return text.to_owned();
    };
    assert!(!id.is_empty());
    text.replace(&format!("in team '{id}'"), "in team '<id>'")
}

struct Inspect(Views);
impl Model for Inspect {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let worker = request.system.contains("managed worker 'alpha'");
        let mut tools = request.tools.iter().map(|t| &t.name).collect::<Vec<_>>();
        tools.sort_unstable();
        let messages = if worker { user_messages(&request) } else { Vec::new() };
        let item = json!({"system":prompt(&request.system),"tools":tools,"messages":messages});
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(item);
        let text = if worker { "checked" } else { "end" };
        ModelStream::new(model_stream([Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)]))
    }
}

fn options(kind: &str) -> TeamOptions {
    let mut role = WorkerRole::new("reviewer", "Read only");
    role.when_to_use = Some("Review changes".into());
    role.instructions = Some("Check all files".into());
    role.tools = Some(["inspect".to_owned()].into());
    role.context = Some(SpawnContext::Fresh);
    TeamOptions {
        roles: if kind == "duplicate" {
            vec![role.clone(), role]
        } else {
            vec![role]
        },
        delegation_mode: if kind == "explicit" {
            DelegationMode::Explicit
        } else {
            DelegationMode::Proactive
        },
        worker_team_tools: if kind == "disabled" {
            WorkerTeamTools::Disabled
        } else {
            WorkerTeamTools::Full
        },
        inherit_lead_tools: Some(kind != "isolated"),
        lead_only_tools: if matches!(kind, "filtered" | "inherited" | "isolated") {
            ["edit".to_owned()].into()
        } else {
            Default::default()
        },
        max_specialty_bytes: Some(16),
        max_task_bytes: (kind == "length").then_some(5),
        model_tool_surface: if kind == "legacy" {
            ModelToolSurface::Legacy
        } else {
            ModelToolSurface::Lean
        },
        progress_updates: true,
        progressive_tool_disclosure: Some(false),
        ..Default::default()
    }
}

fn open(kind: &str, views: Views) -> Result<Team, Error> {
    let lead = Agent::builder("lead")
        .model("offline", "gpt-6-luna")
        .instructions("Lead.")
        .compaction(None)
        .build()?;
    let generated = matches!(kind, "inherited" | "isolated");
    let (id, system) = if generated {
        ("lead", "Lead.")
    } else {
        ("worker", "Work.")
    };
    let mut builder = Agent::builder(id)
        .model("offline", "gpt-6-luna")
        .instructions(system)
        .compaction(None);
    for name in ["inspect", "edit"] {
        builder = builder.tool(tool(
            name,
            name,
            json!({"type":"object","properties":{}}),
            |_: Value, _| async { Ok("unused".to_owned()) },
        ));
    }
    let worker = builder.build()?;
    let session = worker.session().model_provider("offline", Inspect(views.clone()));
    let team = if generated {
        Team::from_lead(session)
    } else {
        Team::builder(lead.session().model_provider("offline", Inspect(views)), session)
    };
    team.options(options(kind)).open()
}

async fn example(kind: &str) -> Result<Value, Error> {
    let views = Views::default();
    let team = open(kind, views.clone())?;
    let role = match kind {
        "restricted" | "explicit" => Some("reviewer".into()),
        "unknown" => Some("absent".into()),
        _ => None,
    };
    let specialty = if kind == "long" { "a".repeat(17) } else { "docs".into() };
    let worker = team
        .spawn(Task {
            name: "alpha".into(),
            task: "Review".into(),
            specialty: Some(specialty),
            role,
            ..Task::default()
        })
        .await?;
    assert_eq!(worker.result().await?.text, "checked");
    team.run("report").await?;
    team.close().await?;
    let calls = views.lock().unwrap_or_else(|e| e.into_inner());
    Ok(json!({"kind":kind,"views":*calls}))
}

#[tokio::test]
async fn worker_role_admission_and_every_request_match_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!("team_roles.json"))?;
    for expected in rows {
        let kind = expected.get("kind").and_then(Value::as_str).ok_or("kind")?;
        let actual = match example(kind).await {
            Ok(row) => row,
            Err(Error::Tool { message, .. } | Error::Config { message }) => {
                json!({"kind":kind,"error":message})
            }
            Err(error) => return Err(error.into()),
        };
        assert_eq!(actual, expected, "{kind}");
    }
    Ok(())
}
