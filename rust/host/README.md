# ai-agent-sdk

Build agents and sessions in Rust, with Tokio for asynchronous execution.
Runs can use your own model callbacks or an HTTP provider. No JavaScript runtime is required.

```rust
use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, model_stream};

async fn example() -> Result<(), Error> {
    let agent = Agent::builder("helper").model("local", "echo").build()?;
    let mut session = agent.session().model_provider("local", |_: ModelRequest| {
        model_stream([Chunk::text_end(0, "Hello"), Chunk::Finish(Finish::Stop)])
    }).open()?;
    assert_eq!(session.run("Hi").await?.text, "Hello");
    Ok(())
}
```

The default configuration supports model callbacks. Enable `provider-http-codecs` for all
four provider protocols, or select `wire-responses`, `wire-openai-chat-completions`,
`wire-anthropic-messages` or `wire-gemini-interactions` individually. HTTP/2 requires
`http2`. The optional `companion-a2a`, `companion-mcp` and `companion-sandbox`
features enable the corresponding integrations.

The SDK uses the MIT license. See LICENSE for the terms.
