# ai-agent-sdk-core

This crate provides the turn state machine and portable policies used by the
SDK's native Node-API and WebAssembly bindings. It has no runtime dependencies.
Rust applications can add it as a path dependency from this repository.

```toml
[dependencies]
ai-agent-sdk-core = { path = "path/to/ai-agent-sdk/rust/core" }
```

Use `host::run_turn` with an async callback that performs each requested action
in your application. The callback can borrow mutable application state across
await points. Host errors retain their original type in `RunError::Host`.
Dropping the run future cancels its pending callback future. Use
`execution::TurnDriver::advance` to drive the same transitions one step at a
time from an existing event loop.

The policy modules can also be used independently. For example, `routing`
orders model fallback routes and `embedding` plans input batches.
Enable individual wire features to use the protocol state machines directly:
`wire-responses`, `wire-anthropic-messages`, `wire-openai-chat-completions`
or `wire-gemini-interactions`. The optional `companion-a2a`, `companion-mcp`
and `companion-sandbox` features expose stream, catalog, reconnect and sandbox policy
to Rust applications. Run
`cargo test -p ai-agent-sdk-core --all-features` for the direct-host
cancellation and ordering examples and the protocol and companion policy suites.
