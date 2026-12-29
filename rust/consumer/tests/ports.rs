use ai_agent_sdk::{
    Agent, Chunk, Clock, Error, Finish, Model, ModelRequest, ModelStream, Moment, PreparedTool, Random, Role, Tool,
    ToolContext, ToolMode, ToolSchema, model_stream,
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU8, Ordering};

struct Fixed;

impl Clock for Fixed {
    fn now(&self) -> Moment {
        Moment {
            at: "2026-01-01T00:00:00.000Z".into(),
            elapsed_ms: 42.0,
        }
    }
}

struct Ids(AtomicU8);

impl Random for Ids {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), Error> {
        bytes.fill(self.0.fetch_add(1, Ordering::SeqCst));
        Ok(())
    }
}

struct Echo;

impl Tool for Echo {
    fn schema(&self) -> ToolSchema {
        ToolSchema {
            name: "echo".into(),
            description: "Repeat the input".into(),
            parameters: json!({"type":"object"}),
            timeout: None,
        }
    }

    fn prepare(&self, args: Value, context: ToolContext) -> Result<PreparedTool, Error> {
        assert_eq!(context.call_id, "call");
        Ok(PreparedTool::new(ToolMode::Exclusive, async move { Ok(args) }))
    }
}

impl Model for Echo {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let tool = request.messages.iter().any(|message| message.role() == Role::Assistant);
        let (block, finish) = if tool {
            (Chunk::text_end(0, "ok"), Finish::Stop)
        } else {
            (
                Chunk::tool_call(0, "call", "echo", json!({"place":"Hue"})),
                Finish::ToolCalls,
            )
        };
        ModelStream::new(model_stream([block, Chunk::usage(5, 2), Chunk::Finish(finish)]))
    }
}

#[tokio::test]
async fn injectable_ports_and_history() -> Result<(), Error> {
    let mut session = Agent::builder("helper")
        .model("local", "test")
        .tool(Echo)
        .build()?
        .session()
        .clock(Fixed)
        .random(Ids(AtomicU8::new(1)))
        .model_provider("local", Echo)
        .open()?;
    let result = session.run("one").await?;
    assert_eq!(result.report.duration_ms, 0.0);
    assert_eq!(result.report.run_id, "01".repeat(16));
    assert_eq!(result.usage.total_tokens, Some(14));
    assert_eq!(result.messages.len(), 4);
    assert_eq!(session.history().len(), 4);
    let next = session.run("two").await?;
    assert_eq!(next.messages.len(), 2);
    assert_eq!(session.history().len(), 6);
    assert_eq!(session.last_report().map(|r| r.model_calls), Some(1));
    Ok(())
}
