//! Resolve context from tools and workspace files without a JavaScript runtime.
mod login_home;
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest,
    context::{ContextSection, ContextSectionState, ResolveContext},
    instructions::ProjectInstructions,
    tool,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Trace = Arc<Mutex<Vec<Value>>>;

fn workspace(root: &Path) -> std::io::Result<()> {
    fs::create_dir(root.join(".git"))?;
    fs::create_dir_all(root.join("src/api"))?;
    for (name, text) in [
        ("AGENTS.md", "Root rule."),
        ("AGENTS.override.md", "Top rule."),
        ("src/AGENTS.md", "Source rule."),
        ("src/api/AGENTS.md", "API rule."),
    ] {
        fs::write(root.join(name), format!("{text}\n"))?;
    }
    Ok(())
}

fn facts(trace: Trace) -> ContextSection {
    ContextSection::new("facts", move |input: ResolveContext| {
        let mut events = trace.lock().unwrap_or_else(|e| e.into_inner());
        events.push(
            json!({"step":input.step,"current":input.current,"agent":input.scope.agent_id,
            "conversation":input.scope.conversation_id.is_some(),"touches":input.touches}),
        );
        let n = events.len();
        async move { Ok(Some(ContextSectionState::new(n.to_string(), format!("Revision {n}")))) }
    })
}

fn sections(request: &ModelRequest) -> Value {
    let items = request
        .messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|block| match block {
            Content::Text(s) if s.starts_with("Revision ") || s.starts_with("Rules.") => Some(s.to_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    json!(items)
}

#[tokio::test]
async fn step_touches_revisions_and_nested_rules_match_typescript() -> Test {
    let reference: Value = serde_json::from_str(include_str!("project_context.json"))?;
    let home = login_home::Home::create()?;
    workspace(&home.0)?;
    let project = ProjectInstructions::new(home.0.clone()).intro("Rules.").section()?;
    let trace = Trace::default();
    let requests = Trace::default();
    let log = requests.clone();
    let read = tool("read", "Read a file", json!({"type":"object"}), |_: Value, _| async {
        Ok("read")
    });
    let mut session = Agent::builder("project")
        .model("offline", "test")
        .instructions("test")
        .tool(read)
        .build()?
        .session()
        .context_section(facts(trace.clone()))
        .context_section(project)
        .model_provider("offline", move |request: ModelRequest| {
            let mut calls = log.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(sections(&request));
            let reply = if calls.len() == 1 {
                let args = json!({"file_path":"src/api/handler.ts"});
                [
                    Ok(Chunk::tool_call(0, "read-1", "read", args)),
                    Ok(Chunk::Finish(Finish::ToolCalls)),
                ]
            } else {
                [Ok(Chunk::text_end(0, "done")), Ok(Chunk::Finish(Finish::Stop))]
            };
            futures_util::stream::iter(reply)
        })
        .open()?;
    session.run("Read").await?;
    session.run("Continue").await?;
    let trace = trace.lock().map_err(|_| "events poisoned")?;
    let requests = requests.lock().map_err(|_| "requests poisoned")?;
    assert_eq!(json!({"trace":*trace,"requests":*requests}), reference);
    Ok(())
}
