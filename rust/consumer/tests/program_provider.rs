//! A runtime offers its executor to opt-in definitions. Its owner still closes it.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Runtime, RuntimeAgentError,
    code_mode::{
        AgentProgram, CodeModeBridge, CodeModeError, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool,
    },
    model_stream,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Trace = Arc<Mutex<Vec<Value>>>;

fn record(log: &Trace, value: Value) {
    log.lock().unwrap_or_else(|error| error.into_inner()).push(value);
}

struct Script(&'static str, Trace);
impl CodeModeExecutor for Script {
    fn id(&self) -> &str {
        self.0
    }
    async fn execute(&self, _: CodeModeRequest, _: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        record(&self.1, json!(self.id()));
        CodeModeRunResult::success(json!(1))
    }
}

fn provider(id: &'static str, trace: &Trace) -> Result<AgentProgram, CodeModeError> {
    CodeModeTool::builder(Script(id, trace.clone()), 4).code_mode()
}

fn runtime(log: Trace) -> ai_agent_sdk::runtime::RuntimeBuilder {
    Runtime::builder()
        .default_model("p", "gpt-6-luna")
        .model_provider("p", move |request: ModelRequest| {
            record(
                &log,
                json!(request.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>()),
            );
            let done = request
                .messages
                .iter()
                .flat_map(|m| m.content.iter())
                .any(|block| block.kind == "tool-result");
            if done || request.tools.is_empty() {
                model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
            } else {
                model_stream([
                    Chunk::tool_call(0, "go", "run_code", json!({"code":"return 1"})),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            }
        })
}

#[tokio::test]
async fn runtime_program_is_opt_in_and_local_provider_wins() -> Result<(), Box<dyn std::error::Error>> {
    let log = Trace::default();
    let requests = Trace::default();
    let definition = || Agent::builder("desk").instructions("check");
    let owner = runtime(requests.clone())
        .code_mode(provider("default", &log)?)
        .build()?;
    owner.agent(definition())?.generate("hi").await?;
    owner
        .agent(definition().use_runtime_code_mode())?
        .generate("hi")
        .await?;
    let local = definition()
        .use_runtime_code_mode()
        .program(provider("explicit", &log)?);
    owner.agent(local)?.generate("hi").await?;
    record(&log, json!(*requests.lock().map_err(|_| "requests")?));
    owner.close(Duration::from_secs(1)).await;
    let empty = runtime(requests).build()?;
    let result = empty.agent(definition().use_runtime_code_mode());
    empty.close(Duration::from_secs(1)).await;
    let Err(RuntimeAgentError::Definition(Error::Tool { code, message })) = result else {
        return Err("expected missing executor".into());
    };
    record(&log, json!([code, message]));
    let expected: Value = serde_json::from_str(include_str!("program_provider.json"))?;
    assert_eq!(json!(*log.lock().map_err(|_| "trace")?), expected);
    Ok(())
}
