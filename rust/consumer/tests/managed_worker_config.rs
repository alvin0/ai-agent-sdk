//! Check the effective policy at each worker request, including finalization.
use ai_agent_sdk::{
    Agent, AgentMode, Chunk, EndReason, Error, Finish, Model, ModelRequest, ModelStream, Team,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool},
    model_stream,
    team::{Task, TeamOptions},
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Vec<String>>>>;

struct Inspect(Log, bool, bool);

impl Model for Inspect {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let mut log = self.0.lock().unwrap_or_else(|e| e.into_inner());
        log.push(request.tools.iter().map(|t| t.name.clone()).collect());
        let n = log.len();
        let (chunk, reason) = match (self.1, n) {
            (true, 1..=3) => (Chunk::tool_call(0, format!("t{n}"), "t", json!({})), Finish::ToolCalls),
            (true, 4) if self.2 => (
                Chunk::tool_call(
                    0,
                    "submit",
                    "submit_result",
                    json!({"summary":"REPORT","evidence":["read"]}),
                ),
                Finish::ToolCalls,
            ),
            _ => (Chunk::text_end(0, "REPORT"), Finish::Stop),
        };
        ModelStream::new(model_stream([chunk, Chunk::Finish(reason)]))
    }
}

struct Script;
impl CodeModeExecutor for Script {
    async fn execute(&self, _: CodeModeRequest, _: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        CodeModeRunResult::success(json!("unused"))
    }
}

fn lead(code: Option<&str>, finalize_steps: Option<u8>) -> Test<Agent> {
    let tool_name = if code.is_some() { "read_file" } else { "t" };
    let agent = Agent::builder("lead")
        .instructions("Lead.")
        .compaction(None)
        .model("p", "gpt-6-luna")
        .tool(tool(
            tool_name,
            tool_name,
            json!({"type":"object"}),
            |_: Value, _| async { Ok(1) },
        ));
    let agent = if let Some(name) = code {
        let program = CodeModeTool::builder(Script, 3)
            .code_mode()
            .map_err(|e| Error::config(e.message))?;
        agent.program(program.name(name).allow(["read_file"]))
    } else {
        agent
            .mode(AgentMode::Deep)
            .limits(ai_agent_sdk::Limits {
                finalize_steps,
                ..Default::default()
            })
            .max_steps(3)
    };
    Ok(agent.build()?)
}

async fn sample(code: Option<&str>, submit: bool, finalize: Option<u8>) -> Test<Value> {
    let log = Log::default();
    let lead = lead(code, finalize)?;
    let model = Inspect(log.clone(), code.is_none(), submit);
    let options = TeamOptions {
        lead_only_tools: code.into_iter().map(str::to_owned).collect(),
        ..Default::default()
    };
    let team = Team::from_lead(lead.session().model_provider("p", model))
        .options(options)
        .open()?;
    let task = Task {
        name: "alpha".into(),
        task: "read".into(),
        ..Default::default()
    };
    let result = team.spawn(task).await?.result().await?;
    team.close().await?;
    let tools = log.lock().unwrap_or_else(|e| e.into_inner());
    Ok(json!({"succeeded":result.reason == EndReason::Completed, "text":result.text, "tools":*tools}))
}

fn expected() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("managed_worker_config.json"))?)
}

#[tokio::test]
async fn a_deep_worker_gets_its_own_finalization_allowance() -> Test {
    assert_eq!(Some(&sample(None, false, None).await?), expected()?.get("copied"));
    assert_eq!(Some(&sample(None, true, None).await?), expected()?.get("submitted"));
    for (steps, key) in [(0, "disabled"), (1, "limited")] {
        assert_eq!(Some(&sample(None, false, Some(steps)).await?), expected()?.get(key));
    }
    Ok(())
}

#[tokio::test]
async fn excluding_the_lead_program_leaves_direct_worker_tools_visible() -> Test {
    for (name, key) in [("run_code", "code"), ("program", "custom")] {
        assert_eq!(Some(&sample(Some(name), false, None).await?), expected()?.get(key));
    }
    Ok(())
}

#[tokio::test]
async fn a_guarded_lead_only_tool_is_not_a_worker_capability() -> Test {
    let lead = Agent::builder("lead")
        .model("p", "gpt-6-luna")
        .instructions("Lead.")
        .compaction(None)
        .tool(tool(
            "deploy",
            "deploy",
            json!({"type":"object"}),
            |_: Value, _| async { Ok(1) },
        ))
        .build()?;
    let log = Log::default();
    let session = lead
        .session()
        .model_provider("p", Inspect(log.clone(), false, false))
        .approve(|_| async { ai_agent_sdk::ApprovalAnswer::Allow });
    let options = TeamOptions {
        lead_only_tools: ["deploy".to_owned()].into_iter().collect(),
        ..Default::default()
    };
    let team = Team::from_lead(session).options(options).open()?;
    let task = Task {
        name: "alpha".into(),
        task: "read".into(),
        ..Default::default()
    };
    team.spawn(task).await?.result().await?;
    team.close().await?;
    let tools = log.lock().map_err(|_| "tool log")?;
    assert_eq!(tools.len(), 1);
    assert!(!tools.iter().flatten().any(|name| name == "deploy"));
    assert_eq!(expected()?.get("leadOnly"), Some(&json!("created")));
    Ok(())
}
