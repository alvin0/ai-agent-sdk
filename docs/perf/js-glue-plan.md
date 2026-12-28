# Shrinking `js_glue`

Decided by the maintainer on 2026-12-28. The same day the goal changed: see [rust-core-first.md](../plans/rust-core-first.md). The aim is not fewer lines here, but a core that a Rust application uses without JavaScript. This file keeps the stages, the measurements and what happens to each part. The classes A to D and the rules that exist only in `js_glue` are in [architecture-audit.md](architecture-audit.md).

`rust/core/src/js_glue` is Rust code that drives live JavaScript objects field by field. It has about 166,000 of the 334,000 lines of Rust in the core that are not type declarations. Two costs come from it:

- **Time.** One event of a model stream needs about 190 calls between Rust and JavaScript.
- **Reuse.** A package for another language cannot use rules and flows that exist only there.

The user's own functions (tools, hooks, event listeners, a custom `fetch`, an own model adapter) stay in JavaScript. Each needs one call. Everything around them moves to the host-neutral part of the core.

## Target shape

1. Rust owns the state of a run: the parser of the stream, the open call, the accounting, the history, the queue of events.
2. JavaScript passes one packet per step: bytes of the network, the result of a tool, the answer of a hook. Rust returns one packet: the next effects and the finished events.
3. A thin adapter turns a packet into the objects that the public API promises, and only when somebody reads them.
4. Every moved flow has a test in plain Rust that runs it without JavaScript.

## Order

| Stage | Part | Why | State |
|---|---|---|---|
| G1 | Network and events: the way of a chunk from the socket to the listener | the largest cost per token | done on 2026-12-28 |
| G1b | A delta with a listener or a stream reader | about 40 µs per delta, 0.1.19 needs about 5 | done on 2026-12-28 |
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, the events of a tool call, and the start of parallel tools | about 400 calls for one interceptor. A stop at one narrow moment could still start the second of two parallel tools | done on 2026-12-28 |
| G3 | Observation and `AgentRuntime` | 1.7 to 2.5 times the CPU of 0.1.19 | done on 2026-12-28, two goals missed |
| G4 | Creating a session, direct runs, and a request with tools that is read as a stream | fixed cost of every small request | at work. Closes at a consistent point, the rest goes to phase 2 |
| G5 | Other paths that are slower than 0.1.19: `embedMany`, starting a runtime, provider plugins, MCP calls, `defineAgent` | 2 to 5 times the time of 0.1.19, and up to 72,000 calls for one `embedMany` | paused. Becomes slices of phase 3 |
| The rest | See [The rest](#the-rest) | rules that a Rust application needs | slices of phases 1 to 4 |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

What stays at the end is a binding layer that calls the user's functions and holds live objects. It contains no rule and no flow of the SDK. The core is optimized at the same time, not after it.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds, on a quiet machine. Calls are counted on WebAssembly. "Before" is the build of 2026-12-28 04:52, "Now" the build after stage G3, one run with 15 rounds for each backend. "0.1.19" is the mean of two earlier runs. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks. Single runs of a tool call or a hook on WASM differ by up to 200 µs.

Other projects use the same machine. Further runs after G3 were disturbed and are not in the table. In them the native ratio to 0.1.19 was 1.2 to 1.45 for the request with observation and 1.5 to 1.9 for the runtime, so 1.26 and 1.34 from the quiet run are the lower end.

| Part | Unit | 0.1.19 | Before, native | Now, native | 0.1.19, second run | Before, WASM | Now, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 569 | 120 | 78 | 408 | 129 | 256 | 166 → 50 | 13 → 6 |
| Tool | one tool call, stream read | 392 | 269 | 224 | 440 | 258 | 282 | 463 → 321 | 27 → 18 |
| Hook | interceptor before or after | ≈0 | 217 | 108 | ≈0 | 268 | 167 | 398 → 11 | 13 → 2 |
| Hook | lifecycle Pre/PostToolUse | 232 | 340 | 151 | 182 | 421 | 243 | 427 → 14 | 15 → 3 |
| Hook | around interceptor | ≈0 | 224 | 119 | ≈0 | 236 | 145 | 569 → 25 | 17 → 3 |
| Hook | beforeStep or afterToolBatch | 219 | 352 | 222 | 155 | 344 | 425 | 181 → 0 | 10 → 2 |
| Event | text delta to onEvent | 3 | 45 | 14 | 4 | 37 | 23 | 17 → 1 | 2 → 1 |
| Event | text delta to a stream reader | 1 | 40 | 15 | 2 | 36 | 13 | 17 → 1 | 2 → 1 |
| Network | chunk of an own adapter | 16 | 17 | 7 | 15 | 12 | 12 | 30 → 8 | 4 → 1 |
| Network | SSE event of OpenAI, run | 47 | 193 | 24 | 42 | 209 | 28 | 176 → 1 | 16 → 2 |
| Network | SSE event of OpenAI, stream | 38 | 161 | 39 | 37 | 162 | 39 | 166 → 3 | 156 → 3 |
| Request | no tool | 2,373 | 2,592 | 2,474 | 2,199 | 2,944 | 2,949 | 3,255 → 3,082 | 144 → 132 |
| Request | one tool | 4,099 | 4,865 | 4,469 | 3,840 | 4,954 | 4,613 | 5,549 → 5,121 | 268 → 243 |
| Request | one tool, stream | 4,113 | 6,132 | 6,021 | 3,968 | 6,303 | 6,346 | 6,879 → 6,224 | 362 → 321 |
| Request | one tool, observation | 6,554 | 14,065 | 7,801 | 6,078 | 16,507 | 10,133 | 22,605 → 5,754 | 804 → 353 |
| Request | 3 steps x 4 tools | 11,079 | 9,015 | 8,904 | 11,119 | 9,955 | 8,326 | 11,092 → 9,136 | 599 → 481 |
| Request | 8 steps x 12 tools | 63,761 | 28,477 | 23,473 | 59,713 | 29,604 | 25,527 | 36,818 → 24,488 | 2,488 → 1,742 |
| Request | runtime, OpenAI, no tool | 7,196 | 14,093 | 9,802 | 7,424 | 18,761 | 11,361 | 18,061 → 7,905 | 816 → 436 |
| Request | direct turn, one tool | 2,219 | 2,988 | 3,006 | 2,286 | 3,740 | 3,394 | 2,776 → 2,633 | 137 → 130 |

Calls of an SSE event with a stream reader include clean-up after the run in the first count.

## Stage G1

- The providers of the SDK (Responses, Chat Completions, Anthropic Messages, Gemini Interactions) have one path from the bytes to the run, in `rust/core/src/provider_http/stream.rs`. A test in plain Rust runs it from the bytes to the history of a run.
- An adapter of an application and a wrapped iterator keep the general path, with one packet per read.
- `js_glue` has 162,510 lines (before: 165,898, tests included). Most of the lines that went away belonged to an older model round that the engine did not use any more. The new path itself replaced about 500 lines.
- Core WASM: 29,570,662 bytes (before: 29,885,118).
- 9,225 tests pass on native and on WASM, 769 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before.

## Stage G1b

- The step that translates the bytes hands a delta to the engine in Rust. A visible delta comes back as its text and two numbers. JavaScript completes the event from the open block. Each delta is still a transition of its own, so a listener can stop, steer or inject at any of them.
- This also works with observation, which `AgentRuntime` has on by default.
- `js_glue` has 162,425 lines. Core WASM: 29,335,320 bytes.
- 9,233 tests pass on native and on WASM, 775 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before.

## Stage G2

- The engine issues one effect for a hook, a tool call or a lifecycle wave, and takes one receipt. JavaScript calls the user's functions, holds their live values, signals and timers, and copies the fields that the engine asks for. Which hook runs, what an answer means, deadlines, retries and permissions stay in Rust (`run_engine/hook_port.rs`, `run_engine/schedule/group.rs`). A test in plain Rust drives a turn through every kind of hook.
- The engine now asks a group of parallel tools for its mode before it announces the first call, as 0.1.19 does. A stop in this moment no longer starts the second tool, and an interceptor no longer misses its first call.
- `js_glue` has 158,128 lines (before: 162,425). TypeScript grew by 1,225 lines net. Core WASM: 28,991,092 bytes (before: 29,335,320). Debt: 563.
- 9,244 tests pass on native and on WASM, 786 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before or fewer differences.
- Goals that were missed: the CPU goals of 60 to 100 µs hold for `around` only. What is left is the ordinary work of the engine for one transition of a turn, not calls to JavaScript.
- Known difference: the moment at which `isConcurrencySafe` is called. With lifecycle hooks 0.1.19 does not call it at all, and the answer has no effect there. The tools run in the same order and with the same parallelism.

## Stage G3

- The engine owns the record of an event until the queue takes it. JavaScript passes a ticket on and sees a record only when an exporter, a processor or a diagnostic read asks for it. Admission, privacy, limits, batches, pauses, retries and the report are in Rust without JavaScript (`observability/pipeline.rs`, `composition/queue/work.rs`). A test in plain Rust goes from a turn to a settled batch.
- An exporter adds 633 calls to JavaScript to a request with one tool (before: 14,701). A request of `AgentRuntime` makes 7,905 calls (before: 15,401).
- A hook that can replace the arguments of a tool makes the call exclusive without a call of `isConcurrencySafe`, as in 0.1.19. This closes the difference that was known after stage G2.
- `js_glue` has 154,556 lines (before: 158,128). TypeScript grew by 1,026 lines net. Core WASM: 28,876,648 bytes (before: 28,991,092). Debt: 563.
- 9,254 tests pass on native and on WASM, 796 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before or fewer differences.
- Goals that were missed: 6,000 calls for a request of `AgentRuntime` (7,905), and 1.2 times the CPU of 0.1.19 for both rows. About 47 % of the CPU that an exporter adds is the privacy filter in Rust, which builds JSON values and drops them again. This is work for the optimization after `js_glue` is gone.

## The rest

Lines in `js_glue` after stage G3, tests included:

| Family | Lines |
|---|---:|
| Model providers, registry, network | 31,531 |
| Sessions, history, compaction, memory, context | 27,540 |
| Agents, teams, turns | 26,600 |
| Shared helpers and the binding layer | 17,747 |
| Run effects, tools, hooks | 17,505 |
| Composition and runtime | 17,375 |
| MCP, A2A, sandbox | 11,916 |
| Skills | 4,342 |
| Total | 154,556 |

Every part is sorted before it moves:

| Class | Share (estimate) | What happens |
|---|---:|---|
| A business logic | 25% | moves into the core, with a test in the Rust SDK |
| B operations of a runtime | 40% | stays in the binding. Shrinks when the core takes typed data instead of asking for properties |
| C compatibility of the TypeScript SDK | 20% | stays in the binding, apart from B |
| D dead or duplicate | 15% | is removed after a check, in small commits |

Order of work:

1. **Dead code** that has no caller: the old turn loop and the old managed team in `agent`, unused operations.
2. **Phase 1:** the rules that a Rust application needs for one agent: request of a stage, order of a model call, end of a run, waiting after an abort, precedence of options.
3. **Phase 2:** compaction limit, approval, nested calls, the live team, the runtime, durable operations and spill.
4. **Phase 3:** failover, retry options, plugins, login, MCP, A2A, embedding.
5. **Phase 4:** journals, skills, decision, what is left.

A slice must not add calls to a measured path without a reason, and it keeps the behaviour of 0.1.19.
