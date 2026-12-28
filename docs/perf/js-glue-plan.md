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
| G1 | Network and events: the way of a chunk from the socket to the listener | the largest cost per token | done on 2026-12-28, except the cost of a delta that somebody listens to: G1b |
| G1b | A delta with a listener or a stream reader | still about 30 µs per delta, 0.1.19 needs about 5 | next |
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, the events of a tool call, and the start of parallel tools | about 400 calls for one interceptor. A stop at one narrow moment can still start the second of two parallel tools | open |
| G3 | Observation and `AgentRuntime` | about twice the CPU of 0.1.19 | open |
| G4 | Creating a session, and direct runs | fixed cost of every small request | open |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds, on a quiet machine. Calls are counted on WebAssembly. "Before" is the build of 2026-12-28 04:52. "0.1.19" is the mean of two runs. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks and up to 200 µs for a tool call on WASM.

| Part | Unit | 0.1.19 | Before, native | G1, native | 0.1.19, second run | Before, WASM | G1, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 413 | 128 | 100 | 506 | 238 | 365 | 166 → 144 | 13 → 10 |
| Tool | one tool call, stream read | 386 | 305 | 324 | 436 | 254 | 341 | 463 → 415 | 27 → 22 |
| Hook | interceptor before or after | ≈0 | 241 | 259 | 34 | 413 | 375 | 398 → 398 | 13 → 13 |
| Hook | lifecycle Pre/PostToolUse | 194 | 350 | 352 | 179 | 420 | 450 | 427 → 427 | 15 → 15 |
| Hook | around interceptor | ≈0 | 288 | 237 | ≈0 | 313 | 302 | 569 → 569 | 17 → 17 |
| Hook | beforeStep or afterToolBatch | 103 | 364 | 334 | 33 | 361 | 334 | 181 → 181 | 10 → 10 |
| Event | text delta to onEvent | 7 | 45 | 34 | 4 | 37 | 44 | 17 → 1 | 2 → 1 |
| Event | text delta to a stream reader | 1 | 40 | 31 | 2 | 36 | 30 | 17 → 1 | 2 → 1 |
| Network | chunk of an own adapter | 16 | 17 | 7 | 16 | 12 | 7 | 30 → 8 | 4 → 1 |
| Network | SSE event of OpenAI, run | 49 | 193 | 19 | 43 | 209 | 30 | 176 → 11 | 16 → 2 |
| Network | SSE event of OpenAI, stream | 41 | 161 | 69 | 37 | 162 | 81 | 166 → 14 | 156 → 4 |
| Request | no tool | 2,403 | 2,592 | 2,746 | 2,482 | 2,944 | 2,664 | 3,255 → 3,171 | 144 → 135 |
| Request | one tool | 3,673 | 4,865 | 4,690 | 4,220 | 4,954 | 5,480 | 5,549 → 5,399 | 268 → 253 |
| Request | one tool, stream | 4,612 | 6,132 | 6,512 | 4,641 | 6,303 | 7,754 | 6,879 → 6,514 | 362 → 335 |
| Request | one tool, observation | 6,842 | 14,065 | 14,300 | 5,911 | 16,507 | 17,002 | 22,605 → 22,455 | 804 → 789 |
| Request | 3 steps x 4 tools | 11,793 | 9,015 | 9,053 | 11,844 | 9,955 | 10,438 | 11,092 → 10,628 | 599 → 545 |
| Request | 8 steps x 12 tools | 63,970 | 28,477 | 27,662 | 61,551 | 29,604 | 28,321 | 36,818 → 34,326 | 2,488 → 2,167 |
| Request | runtime, OpenAI, no tool | 7,218 | 14,093 | 12,509 | 7,555 | 18,761 | 14,998 | 18,061 → 16,980 | 816 → 745 |
| Request | direct turn, one tool | 2,444 | 2,988 | 3,040 | 2,347 | 3,740 | 3,615 | 2,776 → 2,726 | 137 → 134 |

Calls of an SSE event with a stream reader include clean-up after the run in the first count.

## Stage G1

- The providers of the SDK (Responses, Chat Completions, Anthropic Messages, Gemini Interactions) have one path from the bytes to the run, in `rust/core/src/provider_http/stream.rs`. A test in plain Rust runs it from the bytes to the history of a run.
- An adapter of an application and a wrapped iterator keep the general path, with one packet per read.
- `js_glue` has 162,510 lines (before: 165,898, tests included). Most of the lines that went away belonged to an older model round that the engine did not use any more. The new path itself replaced about 500 lines.
- Core WASM: 29,570,662 bytes (before: 29,885,118).
- 9,225 tests pass on native and on WASM, 769 upgrade tests pass on 0.1.19, and the comparison probes have the same results as before.
