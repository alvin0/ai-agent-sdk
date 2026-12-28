# Acceptance of the Rust SDK without JavaScript

Part of [rust-core-first.md](rust-core-first.md), phase 1. A feature is not migrated before its scenario passes here.

## The consumer

`rust/consumer` is a crate with its own `[workspace]` table, so nothing of the repository's workspace reaches it by accident. It depends on `ai-agent-sdk` through Cargo and uses only public items. It is built and tested on a machine without Node.js, npm, pnpm, TypeScript, N-API and WebAssembly.

Rules for the consumer:

- No access to private modules, no feature `js-glue`, no `testing` feature of the core.
- No JSON text as an interface. A scenario that has to build JSON to drive the SDK shows a gap in the public API and does not pass. The arguments and results of a tool and the options of a provider may be JSON values.
- The network is a mock server on 127.0.0.1 or a mock model. The live test is separate.

## Scenarios

| # | Scenario | What it proves |
|---|---|---|
| 1 | Create an agent and a session | definitions are validated, defaults come from the core, errors are typed |
| 2 | A request to a mock model | the request that the model gets, the answer, the report |
| 3 | Streaming | order of events, a slow reader, a reader that stops early |
| 4 | One tool | arguments, validation, result, a tool that fails |
| 5 | Several tools at the same time | parallel and exclusive groups, order of the results, limit |
| 6 | An agent with several steps | step limits, final answer, budgets |
| 7 | History and memory | append, snapshot, restore, compaction, a memory store |
| 8 | Cancellation and time limits | before, during and after a model call and a tool, no work left behind |
| 9 | Retry and recovery | retry with backoff, failover, a stream that breaks, what is billed |
| 10 | Several agents | workers, messages, results, a worker that fails, close |
| 11 | Observation and token accounting | spans and events in order, an exporter, usage with gaps |

Each scenario has the same case in TypeScript, so that both SDKs can be compared: same requests to the model, same order of events, same outcome, same usage.

## Checks of the dependency graph

- `cargo tree -e normal` of the consumer contains no `napi`, `wasm-bindgen`, `js-sys` or `web-sys`.
- The core builds with default features and with each feature alone, without `js-glue`.
- `rust/core/src` outside `js_glue` does not name `js_glue`, except behind the feature.
- The consumer builds and its tests pass with an empty `PATH` apart from the Rust toolchain and a linker.

## Performance

The consumer has a benchmark for the workloads of the plan (simple request, one tool, streaming, several steps, many tools, several agents). It prints CPU time, elapsed time, allocations and peak memory. Its first stable results are the baseline of the Rust SDK. They are not compared with a limit that was made for Node.js.

## State

| # | Scenario | Test | State |
|---|---|---|---|
| 1–11 | | | open |
