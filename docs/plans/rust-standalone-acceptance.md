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

- `cargo tree -e normal,build` contains no `napi`, `wasm-bindgen`, `js-sys`, `web-sys` and no JavaScript engine, on each of the seven supported targets, for the defaults and for every public feature alone (`scripts/rust_graph.py`). `rquickjs` appears only with the feature `code-mode-quickjs`.
- The CI job "Rust (clean runner)" builds, tests and runs an application from the packaged crates in an image that has only Rust and a C linker.
- The core builds with default features and with each feature alone, without `js-glue`.
- `rust/core/src` outside `js_glue` does not name `js_glue`, except behind the feature.
- The consumer builds and its tests pass with an empty `PATH` apart from the Rust toolchain and a linker.

## Performance

The consumer has a benchmark for the workloads of the plan (simple request, one tool, streaming, several steps, many tools, several agents). It prints CPU time, elapsed time, allocations and peak memory. Its first stable results are the baseline of the Rust SDK. They are not compared with a limit that was made for Node.js.

## State

| # | Scenario | Test | State |
|---|---|---|---|
| 1 | Create an agent and a session | `agent.rs`, `ports.rs` | passes |
| 2 | A request to a mock model | `agent.rs`, `ports.rs` | passes |
| 3 | Streaming | `agent.rs`, `scenarios.rs`, `resume.rs`, `http_pressure.rs` | **passes** since `e92c77e2`: order, a slow reader and a reader that stops early, with a mock model and over a real socket. `http_pressure.rs` fills the buffers until the server cannot write any more, and then checks the deadline of an attempt, the idle limit, cancellation and a dropped stream. No connection and no thread is left |
| 4 | One tool | `agent.rs` | passes |
| 5 | Several tools at the same time | `scenarios.rs` | passes |
| 6 | An agent with several steps | `scenarios.rs` | passes |
| 7 | History and memory | `snapshot.rs` | passes: append, snapshot, restore, a shared store with time limits, `Session::compact`. Compaction that starts by itself under pressure is open for Rust |
| 8 | Cancellation and time limits | `scenarios.rs`, `resume.rs`, `deadlines.rs` | passes |
| 9 | Retry and recovery | `retry.rs`, `failover.rs`, `http.rs`, `http_attempts.rs`, `rust/host/tests/runtime_http.rs` | **passes** since `e92c77e2`: the application decides about a failed request, the HTTP provider repeats after a 429, and a route changes to the next model. The four failover cases are recorded on 0.1.19. Every HTTP attempt is billed, also one that breaks or times out (`http_attempts.rs`, recorded on 0.1.19). A deadline also ends an attempt while the reader is slow (`http_pressure.rs`) |
| 10 | Several agents | `delegation.rs`, `team.rs`, `team_close.rs`, `examples/team.rs` | **passes** since `975f6537`: a lead starts two workers by tool calls, both run a tool at the same time, and the lead reads their answers. Seven endings (success, a failed worker, a failed tool, cancellation, close, drop, budget) run with a mock model and over HTTP. Members, results and the token total of six of them are recorded on 0.1.19. After each ending no tool, connection or thread is left |
| 11 | Observation and token accounting | `http_usage.rs`, `usage_projection.rs`, `rust/host/tests/runtime.rs`, `runtime_spans.rs` | **passes** since `adb1002b`: an observer gets events in order, `observe_calls` adds a span for each model and tool call, and six counters of the provider reach the report, the budget and the runtime. A counter that was not sent stays absent. 25 cases over four wire formats and 3 cases of broken attempts share one fixture with 0.1.19 |

The files are in `rust/consumer/tests`. The same cases run on TypeScript in `tests/unit/rust-host/rust-standalone.spec.ts`, and both compare with the observations of 0.1.19 in `parity.json`. `scripts/check-rust-standalone.sh` builds and tests the consumer with a restricted `PATH` and checks the dependency graph. Embeddings are a module of their own: their scenarios are in `rust/host/tests/embedding.rs` and use public items only.

The first numbers of the consumer's benchmark come from a busy machine: a simple request 55 µs of CPU, one tool 113 µs, 8 steps with 12 tools 2.8 ms, peak memory about 7 MB. They get their place in [STATUS.md](../perf/STATUS.md) after a quiet run.

### Which test runs where

Checked on 2026-12-30 against the list of tests that Cargo executes, not against the names of files. The jobs have run locally only, because nothing is pushed.

| Command | CI job | Executes |
|---|---|---|
| `scripts/check-rust-standalone.sh` | `workspace` | all tests of `rust/consumer` with a restricted `PATH`, and the check of the dependency graph |
| `cargo test -p ai-agent-sdk` | `workspace` | the host with default features. 15 files are behind a feature and report "running 0 tests" |
| `cargo test --workspace --features ai-agent-sdk/companion-sandbox` | `workspace` | adds the 6 files of the sandbox |
| `python3 scripts/check-rust-test-targets.py` | `workspace`, and before a release | the core, the host and the consumer with all features. It compares the list of test files with the tests that ran and fails when a file has none. Until 2026-12-29 no job ran `runtime_http.rs`, `runtime_protocols.rs`, 5 files `mcp_*` and 2 files `a2a_*` (finding 2) |
