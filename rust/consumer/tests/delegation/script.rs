//! Both providers use these replies. Only the HTTP peer knows the wire format.
use ai_agent_sdk::{Chunk, Content, Error, Finish, Model, ModelRequest, ModelStream, Usage, model_stream};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::SeqCst},
};

pub(super) enum Reply {
    Call(&'static str, Value),
    Text(&'static str),
    Lost,
}

pub(super) struct Script {
    pub mode: String,
    lead: AtomicU32,
    alpha: AtomicU32,
    beta: AtomicU32,
    pub heard_results: AtomicBool,
    pub saw_tool_error: AtomicBool,
}

impl Script {
    pub fn new(mode: &str) -> Arc<Self> {
        Arc::new(Self {
            mode: mode.into(),
            lead: AtomicU32::new(0),
            alpha: AtomicU32::new(0),
            beta: AtomicU32::new(0),
            heard_results: AtomicBool::new(false),
            saw_tool_error: AtomicBool::new(false),
        })
    }

    pub fn reply(&self, input: &str) -> Reply {
        if input.contains("Lead.") {
            return self.delegate(input);
        }
        let (worker, next) = if input.contains("Read alpha") {
            ("alpha", &self.alpha)
        } else {
            assert!(input.contains("Read beta"), "{input}");
            ("beta", &self.beta)
        };
        if next.fetch_add(1, SeqCst) == 0 {
            return Reply::Call("inspect", json!({"worker":worker}));
        }
        if worker == "beta" && self.mode == "tool" {
            self.saw_tool_error.store(input.contains("inspect failed"), SeqCst);
        } else {
            assert!(input.contains(&format!("checked {worker}")), "{input}");
        }
        match (worker, self.mode.as_str()) {
            ("alpha", _) => Reply::Text("alpha done"),
            (_, "failure") => Reply::Lost,
            _ => Reply::Text("beta done"),
        }
    }

    fn delegate(&self, input: &str) -> Reply {
        match self.lead.fetch_add(1, SeqCst) {
            0 => spawn("alpha"),
            1 => spawn("beta"),
            2 => Reply::Call("wait_agents", json!({"targets":["alpha","beta"]})),
            _ => {
                let result = if self.mode == "failure" { "failed" } else { "beta done" };
                self.heard_results
                    .store(input.contains("alpha done") && input.contains(result), SeqCst);
                Reply::Text("lead done")
            }
        }
    }
}

fn spawn(name: &str) -> Reply {
    let task = format!("Read {name}");
    Reply::Call("spawn_agent", json!({"name":name, "task":task, "context":"fresh"}))
}

pub(super) struct Mock(pub Arc<Script>);

fn input(request: &ModelRequest) -> String {
    let mut text = request.system.to_string();
    for block in request.messages.iter().flat_map(|msg| msg.blocks()) {
        match block {
            Content::Text(value) => text.push_str(value),
            Content::ToolResult { blocks, .. } => {
                for part in blocks {
                    text.push_str(part.fields.get("text").and_then(Value::as_str).unwrap_or_default());
                }
            }
            _ => {}
        }
    }
    text
}

impl Model for Mock {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let (chunk, finish) = match self.0.reply(&input(&request)) {
            Reply::Call(name, args) => {
                assert!(
                    request.tools.iter().any(|schema| schema.name == name),
                    "missing model tool {name}"
                );
                (
                    Chunk::tool_call(0, format!("{name}-{}", request.messages.len()), name, args),
                    Finish::ToolCalls,
                )
            }
            Reply::Text(text) => (Chunk::text_end(0, text), Finish::Stop),
            Reply::Lost => return ModelStream::new(stream::iter([Err(Error::model("OFFLINE", "lost beta"))])),
        };
        let mut usage = Usage::new(3, 2);
        usage.cache_read_tokens = Some(7);
        usage.cache_write_tokens = Some(11);
        usage.reasoning_tokens = Some(1);
        usage.total_tokens = Some(31);
        ModelStream::new(model_stream([chunk, Chunk::Usage(usage), Chunk::Finish(finish)]))
    }
}
