//! Model context is visible only at the adapter. A parsed structured reply leaves the journal text intact.
use ai_agent_sdk::{
    AccountingFuture, Agent, Chunk, EndRunOperationInput, Error, Finish, History, HistoryWrite,
    ModelCallPolicyDecision, ModelCallReport, ModelInvocationContext, ModelRequest, OutputFormat, ProviderOptions,
    RunAccountingPort, Runtime, RuntimeSchema, StartRunOperationInput, model_stream, run_agent, run_turn,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const TEXT: &str = r#"{"done":true}"#;

fn schema() -> Value {
    json!({"type":"object","properties":{"done":{"type":"boolean"}},"required":["done"],"additionalProperties":false})
}
fn provider() -> ProviderOptions {
    let mut options = ProviderOptions::default();
    options.headers.insert("x-app".into(), "desk".into());
    options.body.insert("mode".into(), json!("active"));
    options.body.insert("unset".into(), Value::Null);
    options
}
struct Caller;
impl RunAccountingPort for Caller {
    fn model_invocation(&self) -> ModelInvocationContext {
        ModelInvocationContext {
            provider_options: Some(Arc::new(provider())),
            ..Default::default()
        }
    }
    fn start_operation(&self, _: StartRunOperationInput) -> String {
        "operation".into()
    }
    fn end_operation(&self, _: String, _: EndRunOperationInput) {}
    fn record_model_call(&self, report: ModelCallReport, _: ModelRequest) -> AccountingFuture<ModelCallPolicyDecision> {
        Box::pin(async move { Ok(ModelCallPolicyDecision::accept(report)) })
    }
}

#[derive(Default, Clone)]
struct Capture(Arc<Mutex<Vec<Value>>>);
impl Capture {
    fn push(&self, row: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(row);
    }
    fn rows(&self) -> Value {
        json!(*self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn adapter(&self) -> impl ai_agent_sdk::Model + use<> {
        let captured = self.clone();
        move |request: ModelRequest| {
            let context = request.invocation.as_ref().and_then(|c| c.provider_options.as_ref());
            assert_eq!(
                request.output_format.as_ref().map(OutputFormat::kind),
                Some("json_schema")
            );
            captured.push(json!([request.output_format, context]));
            assert_eq!(json!(request.provider_options), json!(context));
            model_stream([
                Chunk::text_start(0),
                Chunk::delta(0, TEXT),
                Chunk::text_end(0, TEXT),
                Chunk::usage(5, 1),
                Chunk::Finish(Finish::Stop),
            ])
        }
    }
}

async fn direct(agent: bool) -> Test<Value> {
    let (requests, parsed) = (Capture::default(), Capture::default());
    let session = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .build()?
        .session()
        .model_provider("p", requests.adapter())
        .accounting(Caller);
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("prompt", "hi"))?;
    let entry = if agent { run_agent } else { run_turn };
    let mut turn = entry(session, history)?;
    let observed = parsed.clone();
    let response = turn
        .stream()
        .with_output_format(OutputFormat::json_schema("answer", schema()))?
        .with_output_validator(move |item: &Value| {
            observed.push(item.clone());
            true
        })?
        .finish()
        .await?;
    Ok(json!({"requests":requests.rows(),"parsed":parsed.rows(),"text":response.text}))
}

#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
struct Parsed {
    result: u32,
}

async fn bound() -> Test<Value> {
    let (requests, parsed) = (Capture::default(), Capture::default());
    let runtime = Runtime::builder()
        .model_provider("p", requests.adapter())
        .default_model("p", "gpt-6-luna")
        .build()?;
    let agent = runtime.agent(
        Agent::builder("desk")
            .instructions("Use the schema.")
            .provider_options(provider()),
    )?;
    let observed = parsed.clone();
    let parser = RuntimeSchema::new(schema(), move |value: Value| {
        observed.push(value);
        Ok(Parsed { result: 42 })
    });
    assert_eq!(parser.json_schema(), &schema());
    let response = agent
        .stream("hi")?
        .with_structured_output("answer", parser)?
        .finish()
        .await?;
    runtime.close(Duration::from_secs(1)).await;
    let output = response.structured_output::<Parsed>().ok_or("missing parser result")?;
    assert!(response.structured_output::<Value>().is_none());
    Ok(
        json!({"requests":requests.rows(),"parsed":parsed.rows(),"text":response.text,"output":{"result":output.result}}),
    )
}

async fn invalid() -> Test<Value> {
    let requests = Capture::default();
    let runtime = Runtime::builder()
        .model_provider("p", requests.adapter())
        .default_model("p", "gpt-6-luna")
        .build()?;
    let agent = runtime.agent(
        Agent::builder("desk")
            .instructions("Use the schema.")
            .provider_options(provider()),
    )?;
    let format = RuntimeSchema::new(schema(), |_: Value| Ok(f64::NAN));
    let result = agent
        .stream("hi")?
        .with_structured_output("answer", format)?
        .finish()
        .await;
    runtime.close(Duration::from_secs(1)).await;
    match result {
        Err(ref error @ Error::Model { ref code, .. }) => Ok(json!({"code":code,"message":error.run_message()})),
        Err(error) => Err(error.into()),
        Ok(_) => Err("invalid output accepted".into()),
    }
}

#[tokio::test]
async fn both_direct_entries_and_runtime_pass_the_expected_context() -> Test {
    assert_eq!(OutputFormat::Text.kind(), "text");
    let (turn, agent) = tokio::join!(direct(false), direct(true));
    let (success, failure) = tokio::join!(bound(), invalid());
    let result = json!({"direct":[turn?,agent?],"bound":success?,"invalid":failure?});
    assert_eq!(
        result,
        serde_json::from_str::<Value>(include_str!("request_context.json"))?
    );
    Ok(())
}
