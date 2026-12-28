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
| G2 | Hooks: interceptors, `around`, lifecycle hooks, turn hooks, and the events of a tool call | about 400 calls for one interceptor |
| G3 | Observation and `AgentRuntime` | 2.5 times the CPU of 0.1.19 |
| G4 | Creating a session, and direct runs | fixed cost of every small request |

A single tool call is already faster than in 0.1.19 and is not a stage of its own.

## Measurements

`c70-areas.mjs` measures the cost of one unit by difference, for example a run with 600 deltas against a run without. CPU is native. The calls are counted on WebAssembly, in both directions. "Before" is the build of 2026-12-28 04:52, measured while other work ran on the machine. The final values come from a quiet machine.

| Part | Unit | 0.1.19 µs | Before µs | Calls to JS before | Calls to Rust before |
|---|---|---:|---:|---:|---:|
| Network | one SSE event of OpenAI, `run` | 99 | 838 | 176 | 16 |
| Network | one SSE event of OpenAI, `stream` | 85 | 680 | 166 | 15 |
| Network | one chunk of an own adapter | 19 | 38 | 30 | 4 |
| Event | one text delta to `onEvent` | 5 | 65 | 17 | 2 |
| Hook | one `before` or `after` of an interceptor | 28 | 360 | 398 | 13 |
| Hook | one `beforeStep` or `afterToolBatch` | 295 | 535 | 181 | 10 |
| Hook | one lifecycle hook of a tool | 415 | 587 | 427 | 15 |
| Tool | one tool call | 794 | 104 | 166 | 13 |
| Request | no tool | 5,242 | 5,283 | 3,255 | 144 |
| Request | one tool | 9,241 | 10,951 | 5,549 | 268 |
| Request | one tool, `stream` | 8,410 | 13,751 | 6,879 | 362 |
| Request | one tool, observation | 10,270 | 26,816 | 22,605 | 804 |
| Request | `AgentRuntime` with OpenAI, no tool | 9,995 | 25,436 | 18,061 | 816 |
| Request | direct run, one tool | 4,688 | 6,519 | 2,776 | 137 |
| Request | 8 steps with 12 tools | 97,022 | 46,209 | 36,818 | 2,488 |
