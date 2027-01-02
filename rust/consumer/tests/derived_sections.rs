//! Copy and replace all three application catalogs, then run the source again.
use ai_agent_sdk::{
    Agent, AgentBuilder, Chunk, Finish, FunctionTool, InputModality, ModelRequest,
    context::{ContextSection, ContextSectionState},
    skills::Skill,
    tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<String>>>;

fn contents(builder: AgentBuilder, id: &'static str, trace: &Log) -> AgentBuilder {
    let local = tool(id, "Example.", json!({"type":"object"}), |_: Value, _| async { Ok(1) });
    let log = trace.clone();
    let section = ContextSection::new(id, move |_| {
        if let Ok(mut rows) = log.lock() {
            rows.push(id.into());
        }
        async move { Ok(Some(ContextSectionState::new(id, id))) }
    });
    builder
        .tools([local])
        .skill_ids([id])
        .skills([Skill::new(id, "Apply.", "Read.")])
        .context_sections([section])
}

async fn request(agent: &Agent) -> Test<Value> {
    let captured = Arc::new(Mutex::new(Value::Null));
    let rows = captured.clone();
    let mut session = agent
        .session()
        .model_provider("p", move |request: ModelRequest| {
            if let Ok(mut value) = rows.lock() {
                *value = json!({"system":request.system.as_ref(),"accepts":request.input_modalities.as_deref(),
               "tools":request.tools.iter().map(|tool|&tool.name).collect::<Vec<_>>()});
            }
            stream::iter([Ok(Chunk::Finish(Finish::Stop))])
        })
        .open()?;
    session.run("check").await?;
    session.close().await?;
    let definition = agent.definition();
    let mut value = captured.lock().map_err(|_| "requests")?.clone();
    value.as_object_mut().ok_or("missing request")?.extend([
        ("id".to_string(), json!(definition.id)),
        ("name".to_string(), json!(definition.name)),
        ("compact".to_string(), json!(definition.compaction.is_some())),
        ("turns".to_string(), json!(definition.limits.steps)),
        ("calls".to_string(), json!(definition.limits.tool_calls)),
    ]);
    Ok(value)
}

#[tokio::test]
async fn copied_catalogs_are_replaceable_without_mutating_the_original() -> Test {
    let trace = Log::default();
    let initial = contents(
        Agent::builder("desk").model("p", "gpt-6-luna").instructions("Think."),
        "alpha",
        &trace,
    )
    .input_modalities([InputModality::Text])
    .compaction(None)
    .max_steps(4)
    .max_tool_calls(12)
    .build()?;
    let derived = contents(initial.to_builder().id("peer"), "beta", &trace)
        .input_modalities([InputModality::Text, InputModality::Image])
        .max_tool_calls(2)
        .build()?;
    let empty = derived
        .to_builder()
        .tools(Vec::<FunctionTool>::new())
        .skills([])
        .skill_ids(Vec::<String>::new())
        .context_sections([])
        .build()?;
    let variants = [
        request(&derived).await?,
        request(&empty).await?,
        request(&initial).await?,
    ];
    let trace = trace.lock().map_err(|_| "trace")?.clone();
    let expected: Value = serde_json::from_str(include_str!("derived_sections.json"))?;
    let conflict = tool(
        "load_skill",
        "Reserved.",
        json!({"type":"object"}),
        |_: Value, _| async { Ok(1) },
    );
    let invalid = [
        initial.to_builder().tools([conflict]).skill_ids(Vec::<String>::new()),
        initial.to_builder().input_modalities([]),
        initial
            .to_builder()
            .input_modalities([InputModality::Image, InputModality::Image]),
    ]
    .into_iter()
    .map(|builder| match builder.build() {
        Err(ai_agent_sdk::Error::Config { message }) => Ok(message),
        _ => Err("expected configuration error"),
    })
    .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(json!({"trace":trace,"variants":variants,"invalid":invalid}), expected);
    Ok(())
}
