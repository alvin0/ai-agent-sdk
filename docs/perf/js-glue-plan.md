# Shrinking `js_glue`

Decided by the user on 2026-12-28. It comes before the full gate and the release.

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
| G3 | Observation and `AgentRuntime` | 1.7 to 2.5 times the CPU of 0.1.19 | next |
| G4 | Creating a session, direct runs, and a request with tools that is read as a stream | fixed cost of every small request | open |
| G5 | Companion paths that are slower than 0.1.19: `embedMany`, JSON through the wire codecs, the A2A stream, MCP catalogs and calls, provider setup | 1.4 to 5 times the time of 0.1.19 in the measurement of int59, see [final-benchmark.md](final-benchmark.md) | open |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds, on a quiet machine. Calls are counted on WebAssembly. "Before" is the build of 2026-12-28 04:52, "Now" the build after stage G2. "0.1.19" is the mean of two runs. The rows of tools and hooks compare both builds in one session with 25 rounds. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks. Single runs of a tool call on WASM differ by up to 200 µs.

| Part | Unit | 0.1.19 | Before, native | Now, native | 0.1.19, second run | Before, WASM | Now, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 569 | 120 | 81 | 408 | 129 | 140 | 166 → 50 | 13 → 6 |
| Tool | one tool call, stream read | 392 | 269 | 218 | 440 | 258 | 291 | 463 → 321 | 27 → 18 |
| Hook | interceptor before or after | ≈0 | 217 | 84 | ≈0 | 268 | 155 | 398 → 11 | 13 → 2 |
| Hook | lifecycle Pre/PostToolUse | 232 | 340 | 151 | 182 | 421 | 262 | 427 → 19 | 15 → 4 |
| Hook | around interceptor | ≈0 | 224 | 89 | ≈0 | 236 | 90 | 569 → 25 | 17 → 3 |
| Hook | beforeStep or afterToolBatch | 219 | 352 | 263 | 155 | 344 | 296 | 181 → 0 | 10 → 2 |
| Event | text delta to onEvent | 3 | 45 | 14 | 4 | 37 | 14 | 17 → 1 | 2 → 1 |
| Event | text delta to a stream reader | 1 | 40 | 13 | 2 | 36 | 11 | 17 → 1 | 2 → 1 |
| Network | chunk of an own adapter | 16 | 17 | 6 | 15 | 12 | 7 | 30 → 8 | 4 → 1 |
| Network | SSE event of OpenAI, run | 47 | 193 | 26 | 42 | 209 | 23 | 176 → 1 | 16 → 2 |
| Network | SSE event of OpenAI, stream | 38 | 161 | 39 | 37 | 162 | 41 | 166 → 3 | 156 → 3 |
| Request | no tool | 2,373 | 2,592 | 2,520 | 2,199 | 2,944 | 2,621 | 3,255 → 3,164 | 144 → 134 |
| Request | one tool | 4,099 | 4,865 | 4,399 | 3,840 | 4,954 | 4,592 | 5,549 → 5,285 | 268 → 247 |
| Request | one tool, stream | 4,113 | 6,132 | 5,949 | 3,968 | 6,303 | 6,128 | 6,879 → 6,388 | 362 → 325 |
| Request | one tool, observation | 6,554 | 14,065 | 12,954 | 6,078 | 16,507 | 14,721 | 22,605 → 19,986 | 804 → 738 |
| Request | 3 steps x 4 tools | 11,079 | 9,015 | 8,417 | 11,119 | 9,955 | 8,783 | 11,092 → 9,464 | 599 → 489 |
| Request | 8 steps x 12 tools | 63,761 | 28,477 | 23,413 | 59,713 | 29,604 | 24,291 | 36,818 → 25,226 | 2,488 → 1,760 |
| Request | runtime, OpenAI, no tool | 7,196 | 14,093 | 12,050 | 7,424 | 18,761 | 14,441 | 18,061 → 15,401 | 816 → 714 |
| Request | direct turn, one tool | 2,219 | 2,988 | 2,960 | 2,286 | 3,740 | 3,275 | 2,776 → 2,715 | 137 → 132 |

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
