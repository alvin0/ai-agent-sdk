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

| Stage | Part | Why |
|---|---|---|
| G1 | Network and events: the way of a chunk from the socket to the listener | the largest cost per token |
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, the events of a tool call, and the start of parallel tools | about 400 calls for one interceptor. A stop at one narrow moment can still start the second of two parallel tools |
| G3 | Observation and `AgentRuntime` | about twice the CPU of 0.1.19 |
| G4 | Creating a session, and direct runs | fixed cost of every small request |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. Times are CPU in microseconds. Calls are counted on WebAssembly in both directions. "Before" is the build of 2026-12-28 04:52, measured on a quiet machine at 10:23. "≈0" means that the cost is smaller than the noise of the method, which is about 50 µs for hooks.

| Part | Unit | 0.1.19 | Before, native | 0.1.19, second run | Before, WASM | Calls to JS | Calls to Rust |
|---|---|---:|---:|---:|---:|---:|---:|
| Tool | one tool call | 428 | 128 | 562 | 238 | 166 | 13 |
| Tool | one tool call, stream read | 310 | 305 | 388 | 254 | 463 | 27 |
| Hook | interceptor before or after | ≈0 | 241 | 22 | 413 | 398 | 13 |
| Hook | lifecycle Pre/PostToolUse | 171 | 350 | 172 | 420 | 427 | 15 |
| Hook | around interceptor | ≈0 | 288 | ≈0 | 313 | 569 | 17 |
| Hook | beforeStep or afterToolBatch | ≈0 | 364 | 92 | 361 | 181 | 10 |
| Event | text delta to onEvent | 5 | 45 | 4 | 37 | 17 | 2 |
| Event | text delta to a stream reader | 1 | 40 | 3 | 36 | 17 | 2 |
| Network | chunk of an own adapter | 17 | 17 | 15 | 12 | 30 | 4 |
| Network | SSE event of OpenAI, run | 57 | 193 | 47 | 209 | 176 | 16 |
| Network | SSE event of OpenAI, stream | 38 | 161 | 38 | 162 | 166 | 156 |
| Request | no tool | 2,723 | 2,592 | 2,562 | 2,944 | 3,255 | 144 |
| Request | one tool | 3,825 | 4,865 | 3,619 | 4,954 | 5,549 | 268 |
| Request | one tool, stream | 4,371 | 6,132 | 4,246 | 6,303 | 6,879 | 362 |
| Request | one tool, observation | 6,696 | 14,065 | 6,397 | 16,507 | 22,605 | 804 |
| Request | 3 steps x 4 tools | 12,058 | 9,015 | 12,217 | 9,955 | 11,092 | 599 |
| Request | 8 steps x 12 tools | 68,217 | 28,477 | 61,748 | 29,604 | 36,818 | 2,488 |
| Request | runtime, OpenAI, no tool | 7,456 | 14,093 | 7,882 | 18,761 | 18,061 | 816 |
| Request | direct turn, one tool | 2,029 | 2,988 | 2,224 | 3,740 | 2,776 | 137 |
