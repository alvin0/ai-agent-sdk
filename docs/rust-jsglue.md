# JavaScript host glue in Rust

The Core native addon and Core WebAssembly module use the same JavaScript
orchestration code in `rust/core/src/js_glue`. Core native ABI 91 includes
the current entry points. The module is behind the `js-glue` feature. Cargo clients
can keep using `io::Host` and `TokioHost` with the same provider tasks.

## Design

`Js` describes thread-local JavaScript values, property access, calls with an
explicit receiver, construction, and Rust closures callable from JavaScript.
The Node-API adapter roots retained objects and boxes primitives that Node-API
8 cannot reference directly. The WASM adapter retains `JsValue` handles and uses
`js-sys` and wasm-bindgen closures. It uses Web APIs available in Edge runtimes.

The shared Promise driver polls Rust futures on the owning JavaScript thread.
Its await operation attaches JavaScript Promise reactions, and its notification
wakes the effect loop on a microtask. Ordinary effects retain the original
executor’s microtask boundary before a reply reaches the task, so cancellation
can take effect during that turn. Rust closures can also be used as removable
event listeners and scheduled with Web timers. The native adapter confines
raw Node-API operations to one module so that pending exceptions can be retained
without inspecting or coercing the thrown value.

Provider HTTP still issues `io::bridge` effects. The executor preserves the
effect ID, request bytes, abort and drop notifications, and reply protocol.
The glue captures the connection and pipeline facts as `bridgeRequest`.
The same Rust request planner handles direct and deferred setup, including
prepared calls that reuse their encoded body across attempts.
The error table stores the original JS value alongside task-local diagnostic
metadata. When a terminal error carries a handle, decoding recovers that
value. Provider faults use the original SDK `ModelError` constructor from the
calling package. Binding handles for bodies and promises keep platform objects
alive across async effects. The SDK iterator passes acknowledgments back to
Rust as the consumer advances and releases queued acknowledgments on close.

The model-call handle also uses the shared glue. Rust serializes iterator requests,
tracks the first output, and settles the frozen report. The model-stream task
still orders dispatch and cleanup through effects. The consumer receives the
original provider chunks and callback exceptions. The model-call recording in
`tests/fixtures/parity/runtime/model-call-js-glue.json` covers usage, audit delivery,
early return, and provider and consumer exceptions.

Agent run handles use Rust to serialize consumer requests, release the session,
and settle the report and response. The existing agent task drives lifecycle and
publication effects, and thrown callback values travel through its error handles.
The composed session manages its run lease, idle waiters, and shared close promise
in the same glue module. The recordings in
`tests/fixtures/parity/agent-definition/run-handle-glue.json` and
`tests/fixtures/parity/composition/session-value.json` cover early iterator return,
abort, and close. Cargo replays the corresponding publication and admission
decisions through the portable core.

Session input uses the portable admission state while the glue retains the
pending history and original outcome. It validates a queued batch with the
live image retention policy before buffering it. The session event pump skips
input admission for content deltas. The same glue drives final-round result
publication, session memory, skill restoration, turn hook cancellation, and
milestone projection. The session wave recording covers queued snapshots,
callback receivers, and original error and cancellation values.
[Session wave recording](../tests/fixtures/parity/core-internal/session-wave.json)

Observation delivery retains the exporter receiver and shares the active
attempt promise across callers. The portable checkpoint task drives dispatch,
while the shared glue validates acknowledgments and disposes the attempt's
cancellation scope. The recording in
`tests/fixtures/parity/composition/delivery-seal.json` covers sealing while
the exporter is still pending. The observation port snapshots span fields in
policy order and retains the original receiver for its end callback. The
recording in `tests/fixtures/parity/observation/span-snapshot.json` covers
unsampled trace headers and the forwarded callback arguments.

Provider attempt accounting attaches open and finished reports to JavaScript
state, with Rust owning reservation order, first-output marks, checkpoints, and
terminal report assembly. Failover uses the portable routing and discovery
policies and preserves prepared adapter receivers and replay payloads.
Plugin installation uses synchronous bridge effects for staging, rollback, and
disposal, with call-local error handles preserving callback exceptions.
The recordings are under `tests/fixtures/parity/runtime/`.

Model metadata reads adapter-owned properties in the order requested by the
portable validation policy. Rust applies catalog limits, default context and
output settings, and replay projection while retaining JavaScript values.
The registry uses named host callbacks for adapter lookups. Prepared calls
capture their adapter generation, freeze their published configuration, and
reserve dispatch once before invoking the stream.

Provider configuration uses the same bindings for descriptor reads, callback
capture, bounded JSON snapshots, and header layer assembly. The configured HTTP
adapter keeps its public TypeScript class surface. Rust attaches captured
state to the adapter through a JavaScript WeakMap and applies the existing
provider policy to request path, body, and authentication setup. The base
HTTP adapter also uses shared glue to retain the captured connection and
prepared body, forward decoder chunks, and close the transport and decoder
when the reader stops.

Rust also captures configured connection headers and limits, sequences Gemini
and OpenAI embedding calls, and drives the raw and JSON transport sessions.
Session callbacks receive the original Web Response and report usage through
the same provider HTTP task on both bindings. The Gemini wire recording also
replays over loopback HTTP through TokioHost.

Managed team settlement and collaboration use the shared glue for member
subscriptions, deferred report delivery, cancellation, and tool revocation.
The worker and collaboration join tasks still send named host effects through
the bridge. Team member views retain the original outcome objects, and team
timeouts use Web `AbortSignal` on both backends.
The same glue handles worker handoff and result publication, roster views
and unlink callbacks, and the control plane's idle, wake, and disposal
promises. Worker observation uses a named callback effect and the shared
host deadline, retaining the original event and bounded wait.

Scheduled slots, nested program calls, model-round streams, tool registries,
and approval dispatch use the agent bridge. Rust coordinates deadlines and
cleanup while the bridge retains the original callback and stream values.

The agent loop uses shared glue for turn and work-round state, backpressured
turn delivery, approval publication, tool stages, and deep-mode input and
completion. The task bridge preserves exceptions from tools and callbacks.
The TypeScript recordings under `tests/fixtures/parity/{agent-loop,code-mode,deep-mode,tool}/`
cover turn delivery, work-step admission, code-mode narrowing, user-input
settlement, and result retention.

Core history and memory publish JavaScript records through the same portable
journal and admission policies used by Cargo. The shared glue retains stored
payloads, iterators and image retention callbacks. It also drives the skill
catalog's discovery queue. An aborted waiter releases its listener while the
queue still waits for the discovery already in progress.

Lifecycle hook and compaction glue retains callback receivers and live outputs
while the existing bridge tasks decide effect order. The effect host uses Web
fetch, stream readers, clocks and timers in both bindings. Reader cancellation
releases the lock, and timer cancellation removes the abort listener.

The auth-node HTTP/2 transport uses Rust to plan and finish exchanges. MCP
server glue applies request-body limits and coordinates response cleanup,
agent and tool dispatch, and operation deadlines. The sandbox companion uses
the same bridge to compile Bubblewrap and Seatbelt profiles, scan for aliased
inodes, and coordinate local runner selection. Filesystem calls run in the Node
effects or TokioHost. Testkit runs embedding fixture admission and cleanup through
the Core bridge while keeping provider instances and thrown values in JavaScript.

Composition uses the shared glue for provider activation, runtime ownership
and quiescence, observation processing and checkpoints, queue payload identity,
and diagnostic retention. The observation port and provider cleanup recordings
under `tests/fixtures/parity/composition/` replay through both JavaScript bindings
and the Cargo host.

The shared glue also owns catalog flights and cancellation, runtime logger
families, configured session construction and event projection, provider
definition and failover registration, exporter readiness and shutdown, and
embedding input capture. Catalog waiters share discovery while retaining
independent abort listeners. Runtime loggers share sequence state across
children. The composition glue recording includes retained catalog snapshots,
native-tool validation, and early event iterator return.

[Handle contract](../rust/core/src/js_glue.rs) ·
[Node-API adapter](../rust/native/src/js_glue.rs) ·
[WASM adapter](../rust/wasm/src/js_glue.rs) ·
[Host protocol](rust-host-io.md)

Core ABI 88 moves embedding call and retry execution, observation spans, and
registration and handle-cache ownership into shared glue. The existing host
tasks still schedule embedding work and preserve provider exceptions. Vector
arrays retain their original JavaScript identity as the task reorders batches.
Provider and exporter preflight plans retain their captured receivers in weak
maps. The block assembler keeps partial text in Rust and retains closed blocks
and replay metadata by reference. Rust also drives deadlines for memory persistence,
publishes tool-source generations, and constructs bus logger families. The TypeScript recordings under
`tests/fixtures/parity/{composition,embedding,stream}/` cover these paths.

The context estimator captures size facts from live messages and tool schemas.
It keeps JavaScript reducer receivers and uses UTF-16 lengths for the portable
token-cost program. Skill definitions use synchronous effects for getter
reads, manifest iteration and locale collation. Cleanup preserves a thrown
value when the manifest iterator also throws during close.

Retry adapters bind the prepared generation and dispatch the model stream task
through host effects. The shared glue retains original chunks and failures
through attempt buffering, keeps observer receivers, and bounds iterator
teardown with Web timers. The TypeScript recordings replay these paths in
Vitest and the Cargo host.

History captures journal-window positions, assistant tool IDs, event metadata,
and tool pairing through shared glue. The binding retains the original journal
and message objects and passes source codes and pairing metadata to portable
queries. Compaction configuration reads live properties in validation order.
The shared glue assembles checkpoint writes and renders retained memory using
portable range and window policy, keeping JavaScript message identity and
UTF-16 code units.
The run event buffer applies portable byte and event limits, retains original
event values, and wakes pending consumers through JavaScript promises.
Ledger support applies the portable limit and delivery policies while retaining
observation spans, tracker state, and the configured usage estimator.

Rust also projects run terminal records and matches support-safe provider
failures. The JS adapter reads own data descriptors, freezes the projected
records, and tracks their serialized sizes in a WeakMap. Cargo can prepare
the same records from JSON. Usage aggregation and estimator settlement use
the portable accounting policy and host deadline task. The recordings in
`tests/fixtures/parity/accounting/{terminal-projection,usage-glue}.json`
replay through both bindings and Cargo.

Registry routes capture provider metadata and notify subscribers through the
same runtime. The model adapter stream keeps the original iterator and
normalizes terminal errors after dispatch or iteration. Iterator cleanup uses
the existing bounded host task.

Core routes history admission, projection, tool-pair repair, and image retention
through the shared JavaScript glue. History admission batches detached text rows
while keeping the original messages and preserving UTF-16 identifiers. Compaction
applies portable window plans to JavaScript strings and uses the existing summary
task for model dispatch and cleanup.

Skill discovery and generated tools use the same catalog and resource tasks as
Cargo clients. Rust captures provider methods and descriptor metadata, retains
their JavaScript receivers, and preserves the original callback failures through
the host effects. Durable memory uses the portable capacity state directly.
Context optimization retains live hooks and spill-store operations while the
optimizer tasks govern publication and cancellation.
The OpenAI and Gemini generation adapters assemble provider plugins and
connections in shared glue. OpenAI retains the two model adapters and merges
their catalog records using the host's array operations. The Antigravity and
Copilot adapters retain their credential and catalog callbacks with their
original receivers. Their existing provider tasks still drive HTTP effects.
Copilot store capture, adapter construction, and cache setup share a binding
call. A token exchange sends one settlement effect that publishes the token
and clears the pending generation, including cleanup after errors.

Codex store capture and login orchestration retain credential values and
progress callbacks in the binding. Node auth uses Rust for writer queue
settlement, atomic file replacement, and loopback callback handling. The Node
package supplies the filesystem and local server operations. TokioHost replays
the credential-file and provider HTTP recordings through the portable tasks.
Decision adapters use the shared glue for registration, prepared calls, rubric
snapshots, batch delivery, and attempt accounting. The existing decision tasks
still order named effects for model calls, credentials, fetches, retries, and
deadlines. The registration and retry recording replays through both bindings
and TokioHost. [Decision recording](../tests/fixtures/parity/decision/runtime-glue.json)

Testkit report collection, A2A redirect handling, and MCP HTTP response limits
have a combined recording from the pre-integration TypeScript. Vitest replays
the public behavior and TokioHost replays the corresponding portable decisions.
[Wave 7 recording](../tests/fixtures/parity/testkit/m7-glue.json)

The runtime journal uses shared glue for queued writes, delivery
receipts, caller cancellation, and shutdown. The Node package supplies the
filesystem operations and retains the open file handles.

## Migrating a file

1. Record the TypeScript behavior at the public entry point. Include request
   bytes, callback order, thrown values, cancellation and early iterator
   return where relevant. Replay portable outcomes with `TokioHost`.
2. Keep the TypeScript declarations and pass constructors and existing host
   dependencies through the private binding. Move sequencing and branching to
   the shared Rust module. Reuse the host effects for fetch, sleep and user
   callbacks. Preserve getters and method receivers at their original
   evaluation points.
3. Treat JS handles as owning roots. Release event listeners and pending
   effects on every terminal path. Use weak Rust references where a callback
   can be retained by an object that Rust owns. A JS-bound function can carry
   JS state in a cycle that the JS collector can see.
4. Replay on native and WASM, then measure the normal public path. The same
   amount of work can cost more when property reads or Promise reactions cross
   the JS boundary individually. Keep effect acknowledgments and read demand
   in the performance comparison.

## Offline verification

The replay in `tests/fixtures/parity/js-glue/transport.json` was recorded
through the ABI 54 TypeScript provider bridge and task executor, reproducing
the pilot's recording byte for byte. It covers
request serialization, JSON decoding, HTTP rate-limit metadata, and a
throwing host callback. Vitest also exercises a JavaScript-only case where
result decoding resolves a callback error handle after an async suspension,
plus an isolated UTF-16 surrogate in a consumer-stop reason.

Build the SDK artifacts, workspace packages, and CLI before running the
forced-backend tests. The stream measurement uses a local Web Response with
16,000 Chat Completions deltas. The metric measures the time from opening the
public stream to its last item and reports the middle of three samples.

```sh
pnpm rust:artifacts && pnpm workspace:build && pnpm build:cli
SDK_MEASURE_JS_GLUE=1 SDK_JS_GLUE_MEASURE_FILE=/tmp/jsglue-samples.jsonl \
  pnpm test:rust-runtime native js-glue-benchmark
SDK_MEASURE_JS_GLUE=1 SDK_JS_GLUE_MEASURE_FILE=/tmp/jsglue-samples.jsonl \
  pnpm test:rust-runtime wasm js-glue-benchmark
pnpm test:rust-runtime native provider-http rust-host copilot-attempts
pnpm test:rust-runtime wasm provider-http rust-host copilot-attempts
```

With the normal release profiles, the ABI 54 base (`4291f4e`) and integrated
ABI 56 build produced the following wall-clock measurements on the same host.

| Offline check | Binding | ABI 54 | ABI 56 |
| --- | --- | ---: | ---: |
| 16,000 deltas, median of three | Native | 571 ms | 379 ms |
| 16,000 deltas, median of three | WASM | 370 ms | 433 ms |
| Copilot attempt-accounting spec, test time | Native | 12.80 s | 6.09 s |
| Copilot attempt-accounting spec, test time | WASM | 13.61 s | 6.83 s |

All three Copilot cases passed in all four runs, including the 110-seed
attempt-accounting property.

## Limitations

The Rust trait cannot make cross-language reference cycles visible to the
JavaScript collector. WASM closures handed to JS rely on host support for closure
finalization to reclaim their allocation once unreachable. Manual listener
removal and promptly dropping settled state remain important. Host calls can
synchronously reenter Rust, so release `RefCell` borrows before calling JS.
Values with significant UTF-16 code units should stay in their JS handles until
the existing lossless serialization boundary. Converting a value with `Js::text`
is appropriate for ASCII control tags such as effect kinds.

Node-specific code can use the same orchestration pattern with capabilities
injected by Node entry points. Loading Node modules from a WASM glue module
would break Edge consumers. Public class identity, module loading, and the
TypeScript declaration surface still require package-specific work.

## Remaining TypeScript

The ABI 56 sample classified ten of the largest package source files by contiguous section.
Counts exclude blank and comment-only lines and assign a mixed line to the
dominant responsibility of its section. Glue includes live object and class
state, callback calls, promises, effect plumbing, and result assembly.
Portable policy covers local validation, decisions and calculations that could
move through the existing portable core interface. Declarations include
imports, type signatures and thin exported entry points.

| File under `packages/` | JS glue | Declarations and facades | Portable policy | Runtime loader |
| --- | ---: | ---: | ---: | ---: |
| `core/src/internal/rust-host/agent-session.ts` | 321 | 48 | 43 | 0 |
| `core/src/internal/rust-runtime/index.ts` | 0 | 371 | 0 | 31 |
| `core/src/internal/rust-host/agent-session-run-handle.ts` | 310 | 53 | 34 | 0 |
| `core/src/agent/team/managed.ts` | 281 | 48 | 65 | 0 |
| `core/src/runtime/model-call-runtime.ts` | 299 | 26 | 68 | 0 |
| `core/src/agent/team/managed-spawn-host.ts` | 245 | 69 | 71 | 0 |
| `observability-node/src/journal/runtime-store.ts` | 301 | 45 | 35 | 0 |
| `observability-node/src/journal.ts` | 278 | 37 | 60 | 0 |
| `core/src/observability/bus.ts` | 323 | 44 | 6 | 0 |
| `core/src/internal/rust-host/ledger-host.ts` | 304 | 32 | 37 | 0 |
| **Total** | **2,662** | **773** | **419** | **31** |

The sample marks 69% of its 3,885 code lines as candidates for JS glue migration.
Applying that rate to 68,000 remaining lines gives approximately 47,000 candidate
lines. This is a planning estimate from large files dominated by Core host
orchestration. Smaller modules and declaration-heavy packages can have a
different mix, and the estimate excludes engineering work to preserve hot-path
performance and public class behavior.
