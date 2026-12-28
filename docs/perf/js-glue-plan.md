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
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, the events of a tool call, and the start of parallel tools | about 400 calls for one interceptor. A stop at one narrow moment can still start the second of two parallel tools | next |
| G3 | Observation and `AgentRuntime` | about twice the CPU of 0.1.19 | open |
| G4 | Creating a session, and direct runs | fixed cost of every small request | open |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds, on a quiet machine. Calls are counted on WebAssembly. "Before" is the build of 2026-12-28 04:52, "Now" the build after stage G1b. "0.1.19" is the mean of two runs. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks and up to 200 µs for a tool call on WASM.

| Part | Unit | 0.1.19 | Before, native | Now, native | 0.1.19, second run | Before, WASM | Now, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 447 | 128 | 124 | 507 | 145 | 154 | 166 → 144 | 13 → 10 |
| Tool | one tool call, stream read | 335 | 305 | 235 | 371 | 254 | 400 | 463 → 415 | 27 → 22 |
| Hook | interceptor before or after | ≈0 | 241 | 249 | 22 | 413 | 338 | 398 → 398 | 13 → 13 |
| Hook | lifecycle Pre/PostToolUse | 198 | 350 | 360 | 187 | 420 | 511 | 427 → 427 | 15 → 15 |
| Hook | around interceptor | ≈0 | 288 | 253 | ≈0 | 313 | 298 | 569 → 569 | 17 → 17 |
| Hook | beforeStep or afterToolBatch | 88 | 364 | 326 | 94 | 361 | 415 | 181 → 181 | 10 → 10 |
| Event | text delta to onEvent | 5 | 45 | 16 | 2 | 37 | 27 | 17 → 1 | 2 → 1 |
| Event | text delta to a stream reader | 0 | 40 | 14 | 0 | 36 | 15 | 17 → 1 | 2 → 1 |
| Network | chunk of an own adapter | 16 | 17 | 6 | 15 | 12 | 7 | 30 → 8 | 4 → 1 |
| Network | SSE event of OpenAI, run | 49 | 193 | 23 | 44 | 209 | 23 | 176 → 1 | 16 → 2 |
| Network | SSE event of OpenAI, stream | 36 | 161 | 44 | 37 | 162 | 49 | 166 → 3 | 156 → 3 |
| Request | no tool | 2,581 | 2,592 | 2,493 | 2,503 | 2,944 | 2,810 | 3,255 → 3,172 | 144 → 135 |
| Request | one tool | 4,188 | 4,865 | 4,645 | 4,012 | 4,954 | 4,990 | 5,549 → 5,400 | 268 → 253 |
| Request | one tool, stream | 3,842 | 6,132 | 6,099 | 4,071 | 6,303 | 7,221 | 6,879 → 6,515 | 362 → 335 |
| Request | one tool, observation | 6,626 | 14,065 | 14,433 | 6,580 | 16,507 | 16,824 | 22,605 → 22,456 | 804 → 789 |
| Request | 3 steps x 4 tools | 11,734 | 9,015 | 8,913 | 11,624 | 9,955 | 10,368 | 11,092 → 10,629 | 599 → 545 |
| Request | 8 steps x 12 tools | 65,757 | 28,477 | 26,058 | 61,270 | 29,604 | 30,284 | 36,818 → 34,327 | 2,488 → 2,167 |
| Request | runtime, OpenAI, no tool | 7,688 | 14,093 | 14,633 | 7,371 | 18,761 | 15,539 | 18,061 → 16,982 | 816 → 746 |
| Request | direct turn, one tool | 2,349 | 2,988 | 3,012 | 2,076 | 3,740 | 3,539 | 2,776 → 2,727 | 137 → 134 |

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
