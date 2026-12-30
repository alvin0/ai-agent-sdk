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

Enable `code-mode-quickjs` to run programs locally with `code_mode::QuickJsCodeExecutor`.
This optional feature needs a C compiler at build time to compile the bundled QuickJS engine.
The default build leaves out the engine. Each invocation gets a fresh runtime with only
the child tools granted by the application.

Each VM runs on its own OS thread with a 2 MiB stack. Cancellation or a wall deadline
closes the tool bridge and preserves logs collected up to that point. The executor waits
up to 50 ms for the thread to release the VM. An in-process thread cannot be killed safely.
A native string search, for example, may keep consuming CPU and memory after the caller
returns. It does not hold up Tokio shutdown or process exit. Use a separate process if
you need forcible termination.

The observer receives `Detached` if shutdown exceeds the grace period and `Exited` after release.
At two detached workers across the process, new calls fail with `QUICKJS_WORKER_LIMIT` before
a thread starts. Calls already admitted may exceed that count. Use
`QuickJsCodeExecutor::detached_workers()` to read the current count and
`QuickJsCodeExecutor::set_detached_worker_limit` to change the threshold for all executors.

The SDK uses the MIT license. See LICENSE for the terms.
