//! Catalog behaviour recorded against both direct entry points of 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, FunctionTool, History, HistoryWrite, ModelRequest, Tool, ToolChoice, ToolFilter,
    ToolMode, ToolRegistry, filter_tools_by_depth, run_agent, run_turn, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn named(name: &str) -> FunctionTool {
    tool(name, "Tool", json!({"type":"object"}), |_: Value, _| async { Ok(1) })
}

fn refused<T>(result: Result<T, Error>) -> Test<Value> {
    let Err(Error::Tool { code, message }) = result else {
        return Err("expected registry refusal".into());
    };
    Ok(json!([code, message]))
}

fn mode(value: ToolMode) -> &'static str {
    if matches!(value, ToolMode::Parallel) {
        "parallel"
    } else {
        "exclusive"
    }
}

fn registry() -> Test<Value> {
    let tools = ToolRegistry::new();
    let pair: [Arc<dyn Tool>; 2] = [Arc::new(named("a").parallel()), Arc::new(named("b"))];
    let remove = tools.register_all(pair)?;
    let mut filter = ToolFilter {
        deny: vec!["b".into()],
        allow: None,
    };
    let deny = tools.view(filter.clone())?;
    filter.allow = Some(vec!["b".into(), "a".into()]);
    let allow = tools.view(filter)?;
    let failed: [Arc<dyn Tool>; 2] = [Arc::new(named("c")), Arc::new(named("a"))];
    let duplicate = refused(tools.register_all(failed))?;
    let unknown = refused(tools.view(ToolFilter {
        deny: vec!["c".into()],
        allow: None,
    }))?;
    let before = [tools.names(), deny.names(), allow.names()];
    let modes = ["a", "b", "missing"].map(|name| {
        [
            mode(tools.execution_mode(name, &json!({}))),
            mode(deny.execution_mode(name, &json!({}))),
        ]
    });
    let pinned = allow.for_request();
    tools.register(named("d"))?;
    let live = [deny.names(), allow.names()];
    remove.remove();
    tools.register(named("a"))?;
    remove.remove();
    assert!(pinned.has("a") && !pinned.has("b") && !deny.has("b"));
    assert_eq!(mode(pinned.execution_mode("a", &json!({}))), "parallel");
    assert_eq!(mode(allow.execution_mode("a", &json!({}))), "exclusive");
    assert!(tools.has("a") && tools.get("b").is_none());
    let filtered = deny.schemas().into_iter().map(|s| s.name).collect::<Vec<_>>();
    let depth = [false, true].map(|child| {
        let tools = ["spawn_agent", "d", "spawn_agents", "close_agent"].map(|s| named(s).schema());
        filter_tools_by_depth(tools, Default::default(), child)
            .into_iter()
            .map(|s| s.name)
            .collect::<Vec<_>>()
    });
    Ok(
        json!({"before":before,"modes":modes,"live":live,"depth":depth,"duplicate":duplicate,
        "unknown":unknown,"after":tools.names(),"filtered":filtered}),
    )
}

fn prompt() -> Test<History> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("q", "hi"))?;
    Ok(history)
}

fn answer() -> Vec<Chunk> {
    vec![
        Chunk::text_start(0),
        Chunk::delta(0, "done"),
        Chunk::text_end(0, "done"),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

type Calls = Arc<Mutex<Vec<&'static str>>>;
fn logged(log: Calls, label: &'static str) -> FunctionTool {
    tool("next", "Read", json!({"type":"object"}), move |_: Value, _| {
        let capture = log.clone();
        async move {
            capture.lock().map_err(|_| Error::host("log"))?.push(label);
            Ok(1)
        }
    })
}

fn issue(step: usize, together: bool) -> Vec<Chunk> {
    let mut tools = match (step, together) {
        (1, true) => vec![
            Chunk::tool_call(0, "1", "load", json!({})),
            Chunk::tool_call(1, "2", "next", json!({})),
        ],
        (1, false) => vec![Chunk::tool_call(0, "1", "load", json!({}))],
        (2, false) => vec![Chunk::tool_call(0, "2", "next", json!({}))],
        _ => return answer(),
    };
    tools.extend([Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]);
    tools
}

async fn run(agent: bool, together: bool) -> Test<Value> {
    let tools = ToolRegistry::new();
    let calls = Calls::default();
    let remove = Arc::new(tools.register(logged(calls.clone(), "old"))?);
    let (live, log) = (tools.clone(), calls.clone());
    let withdraw = tools.register(tool("load", "Replace", json!({"type":"object"}), move |_: Value, _| {
        let (live, log, remove) = (live.clone(), log.clone(), remove.clone());
        async move {
            remove.remove();
            live.register(logged(log.clone(), "replacement"))?;
            log.lock().map_err(|_| Error::host("log"))?.push("load");
            Ok(1)
        }
    }))?;
    let requests = Arc::new(Mutex::new(Vec::new()));
    let capture = requests.clone();
    let builder = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .tool_catalog(tools.catalog())
        .model_provider("p", move |request: ModelRequest| {
            let mut rows = capture.lock().unwrap_or_else(|e| e.into_inner());
            rows.push(request.tools.iter().map(|s| s.name.clone()).collect::<Vec<_>>());
            let chunks = issue(rows.len(), together);
            stream::iter(chunks.into_iter().map(Ok))
        });
    let direct = if agent { run_agent } else { run_turn };
    let result = direct(builder, prompt()?)?.finish().await.0;
    withdraw.remove();
    assert_eq!(result?.text, "done");
    let calls = calls.lock().map_err(|_| "calls")?.clone();
    let requests = requests.lock().map_err(|_| "requests")?.clone();
    Ok(json!({"calls":calls,"requests":requests}))
}

async fn steering(agent: bool) -> Test<Value> {
    use ai_agent_sdk::{Content, Role, RunHandle};
    let handle = Arc::new(std::sync::OnceLock::<RunHandle>::new());
    let input = handle.clone();
    let t = tool("t", "Send", json!({"type":"object"}), move |_: Value, _| {
        let delivery = input.clone();
        async move {
            delivery.get().ok_or_else(|| Error::host("run"))?.inject("late").await?;
            Ok(1)
        }
    });
    let messages = Arc::new(Mutex::new(Vec::new()));
    let seen = messages.clone();
    let builder = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .tool(t)
        .build()?
        .session()
        .model_provider("p", move |r: ModelRequest| {
            let mut log = seen.lock().unwrap_or_else(|e| e.into_inner());
            let rows = r
                .messages
                .iter()
                .filter(|m| m.role() == Role::User)
                .flat_map(|m| m.blocks())
                .filter_map(|part| match part {
                    Content::Text(s) => Some(s.to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            log.push(rows);
            let chunks = if log.len() == 1 {
                vec![
                    Chunk::tool_call(0, "id", "t", json!({})),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            } else {
                vec![
                    Chunk::text_start(0),
                    Chunk::delta(0, "settled"),
                    Chunk::text_end(0, "settled"),
                    Chunk::usage(5, 2),
                    Chunk::Finish(Finish::Stop),
                ]
            };
            stream::iter(chunks.into_iter().map(Ok))
        });
    let direct = if agent { run_agent } else { run_turn };
    let mut turn = direct(builder, prompt()?)?;
    let mut run = turn.stream();
    handle.set(run.handle()).map_err(|_| "bound")?;
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), run.finish()).await??;
    let prompts = messages.lock().map_err(|_| "log")?.clone();
    Ok(json!({"prompts":prompts,"text":result.text}))
}

async fn sampling(agent: bool) -> Test<Value> {
    let seen = Arc::new(Mutex::new(Value::Null));
    let log = seen.clone();
    let builder = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .temperature(0.0)
        .top_p(0.75)
        .stop(["first", "last"])
        .max_tokens(32)
        .build()?
        .session()
        .model_provider("p", move |r: ModelRequest| {
            let values = json!({"temperature":r.sampling.temperature.map(|n|n.to_string()),
                "topP":r.sampling.top_p,"stop":r.sampling.stop,"maxTokens":r.max_tokens});
            *log.lock().unwrap_or_else(|e| e.into_inner()) = values;
            stream::iter(answer().into_iter().map(Ok))
        });
    let direct = if agent { run_agent } else { run_turn };
    direct(builder, prompt()?)?.finish().await.0?;
    let values = seen.lock().map_err(|_| "sample")?.clone();
    Ok(values)
}

async fn choices(agent: bool) -> Test<Value> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let direct = if agent { run_agent } else { run_turn };
    for choice in [
        ToolChoice::None,
        ToolChoice::Auto,
        ToolChoice::Required,
        ToolChoice::Tool("t".into()),
    ] {
        let log = seen.clone();
        let session = Agent::builder("desk")
            .model("p", "gpt-6-luna")
            .tool(named("t"))
            .tool_choice(choice)
            .build()?
            .session()
            .model_provider("p", move |r: ModelRequest| {
                let tools = r.tools.iter().map(|t| &t.name).collect::<Vec<_>>();
                let choice = r.tool_choice.map(|v| match v {
                    ToolChoice::Tool(name) => json!({"type":"tool","name":name}),
                    other => json!(other.kind()),
                });
                log.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(json!({"choice":choice,"tools":tools}));
                stream::iter(answer().into_iter().map(Ok))
            });
        direct(session, prompt()?)?.finish().await.0?;
    }
    Ok(json!(seen.lock().map_err(|_| "log")?.clone()))
}

#[tokio::test]
async fn registration_projection_replacement_and_choices() -> Test {
    let original: Value = serde_json::from_str(include_str!("direct_catalog.json"))?;
    let value = json!({"steering":[steering(false).await?,steering(true).await?],
        "registry":registry()?,"runs":[run(false,false).await?,run(true,false).await?],
        "grouped":[run(false,true).await?,run(true,true).await?],
        "sampling":[sampling(false).await?,sampling(true).await?],
        "selection":[choices(false).await?,choices(true).await?]});
    assert_eq!(value, original);
    Ok(())
}
