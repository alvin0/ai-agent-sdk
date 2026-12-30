//! Output formats, phase changes and validation recorded with upgrade-agent-structured.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, OutputFormat, ToolChoice, model_stream, tool};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

type Test = Result<(), Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

fn record(log: &Mutex<Vec<Value>>, value: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(value);
    }
}

#[derive(Deserialize)]
struct Table {
    cases: Vec<Case>,
    names: Vec<Option<String>>,
}

#[derive(Deserialize)]
struct Case {
    format: Option<OutputFormat>,
    invocation: Option<OutputFormat>,
    tools: Option<bool>,
    disabled: Option<bool>,
    validation: Option<String>,
    replies: VecDeque<String>,
    expected: Expected,
}

#[derive(Deserialize)]
struct Expected {
    requests: Vec<Value>,
    seen: Vec<Value>,
    text: String,
    reason: String,
    code: Option<String>,
    message: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    done: bool,
}

fn settings(input: &ModelRequest) -> Value {
    let mut item = serde_json::Map::new();
    if let Some(format) = &input.output_format {
        item.insert("outputFormat".into(), json!(format));
    }
    if let Some(choice) = &input.tool_choice {
        item.insert("toolChoice".into(), json!(choice));
    }
    Value::Object(item)
}

fn builder() -> ai_agent_sdk::AgentBuilder {
    Agent::builder("a").model("p", MODEL).instructions("Respond.")
}

impl Case {
    fn agent(&mut self) -> Result<Agent, Error> {
        let mut agent = builder();
        if self.tools == Some(true) {
            agent = agent.tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
                Ok("ok".to_owned())
            }));
        }
        if self.disabled == Some(true) {
            agent = agent.tool_choice(ToolChoice::None);
        }
        if let Some(format) = self.format.take() {
            agent = agent.output_format(format);
        }
        agent.build()
    }

    async fn run(mut self) -> Test {
        let agent = self.agent()?;
        let replies = Mutex::new(self.replies);
        let capture = Arc::new(Mutex::new(Vec::new()));
        let requests = capture.clone();
        let mut session = agent
            .session()
            .model_provider("p", move |input: ModelRequest| {
                record(&requests, settings(&input));
                let text = replies
                    .lock()
                    .ok()
                    .and_then(|mut rows| rows.pop_front())
                    .unwrap_or_default();
                model_stream([Chunk::text_end(0, text), Chunk::Finish(Finish::Stop)])
            })
            .open()?;
        let mut run = session.stream("check");
        if let Some(format) = self.invocation {
            run = run.with_output_format(format)?;
        }
        let values = Arc::new(Mutex::new(Vec::new()));
        if let Some(mode) = self.validation {
            let seen = values.clone();
            run = run.with_output_validator(move |value: &Value| {
                record(&seen, value.clone());
                mode == "accept"
            })?;
        }
        let result = run.finish().await;
        assert_eq!(*capture.lock().map_err(|_| "capture")?, self.expected.requests);
        assert_eq!(*values.lock().map_err(|_| "seen")?, self.expected.seen);
        match result {
            Ok(response) => {
                assert_eq!(response.reason.kind(), self.expected.reason);
                assert_eq!(response.text, self.expected.text);
                if response.text.contains("done") {
                    assert!(response.output::<Answer>()?.done);
                }
            }
            Err(Error::Model { code, message, .. }) => {
                assert_eq!(self.expected.reason, "error");
                assert_eq!(Some(code), self.expected.code);
                assert_eq!(Some(message), self.expected.message);
            }
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
}

fn fixture() -> Result<Table, serde_json::Error> {
    serde_json::from_str(include_str!("structured.json"))
}

#[tokio::test]
async fn schemas_and_validators_only_apply_to_the_final_output() -> Test {
    let table = fixture()?;
    assert_eq!(table.cases.len(), 10);
    for case in table.cases {
        case.run().await?;
    }
    Ok(())
}

#[test]
fn checked_output_format_names_match_the_definition() -> Test {
    let names = [
        String::new(),
        "a b".into(),
        "a".repeat(65),
        "a".repeat(64),
        "item-2_ok".into(),
    ];
    let table = fixture()?;
    assert_eq!(table.names.len(), names.len());
    for (name, expected) in names.into_iter().zip(table.names) {
        let format = OutputFormat::json_schema(name, json!({"type":"object"}));
        match builder().output_format(format).build() {
            Ok(_) => assert_eq!(None, expected),
            Err(Error::Config { message }) => assert_eq!(Some(message), expected),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
