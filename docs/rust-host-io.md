# Rust host I/O

`ai_agent_sdk_core::io::Host` defines typed effects for streaming HTTP, timers,
clocks, entropy, named JSON callbacks and logging. Its native async trait
methods and body reads have no `Send` bound. A host may use `Option<B>` for an
HTTP body that can be absent. Random byte generation returns an error when the
entropy source fails. Use a monotonic clock for idle accounting.

An `AbortController` records one JSON reason and exposes a cloneable local
`AbortSignal`. A signal can be awaited or observed through a registration
that unregisters when dropped. A child controller forwards the parent's
reason and can run `timeout_after` alongside the operation. The first
abort wins. Hosts release requests, body reads and timers when their futures
are dropped. Hosts that spawn detached work own its cancellation.

Bindings can own a `LocalTask` and poll it on their event loop when host
promises settle. A pending poll yields control to the caller. `block_on`
is for synchronous tests, and `ScriptedHost` provides queued responses,
body chunks and a manually advanced clock with the `testing` feature.

The `ai-agent-sdk` crate re-exports the core and provides `TokioHost`.
Run its futures with a current-thread Tokio runtime or a `LocalSet`. It
uses reqwest with rustls and platform trust roots, disables redirects,
and registers local async functions with `with_callback`.

`core::http::open_sse` validates HTTP status, media type, body presence and
declared length before exposing a pull-based stream. Each read enforces
response byte and chunk limits and SSE event and UTF-16 buffer limits.
Nonempty chunks and comments refresh the idle deadline. EOF, cancellation,
failure and consumer drop release the body through ownership. Protocol
codecs select their terminal markers and can use `TerminalFinish` to
hold the finish until successful EOF.

The private Native and WASM `sseCollect(requestJson, limitsJson, host.sync, body?)`
factory runs this stream through a `BridgeTask`. The request JSON contains
`url`, `method` and optional header pairs. Pass a request body as a separate
`Uint8Array`, with an empty array representing a present zero-byte body.
The limits JSON accepts camel-case overrides for `SseLimits` and defaults
omitted fields. The task emits `{event, data}` values and finishes with
`null` or a `{code, message, status, cause?}` error. The private
`callHost(callback, payloadJson)` factory runs a single named JSON callback.

The native and WASM bindings run the same [Rust JavaScript executor](rust-jsglue.md).
Each poll returns newly issued effects and an optional result. The executor
dispatches concurrent effects by ID. A fetch effect carries
`{url, method, headers, hasBody}`. For a pending fetch with a body,
`task.requestBody(id)` returns a typed-array copy. It returns `null` for
an absent body or unavailable ID. Response chunks use typed arrays, and
`null` marks EOF. The synchronous `random` dispatch returns a
`Uint8Array` of the requested length. Clock and log replies are strings.

When a JavaScript effect throws or the caller aborts, the executor stores
the original value in a task-local registry and sends
`{handle: number, name: string, message: string, code?: string | number}`.
The name, message and code are diagnostic metadata. Rust keeps this object
in `HostError::Callback`, `HostError::Network` or `HostError::Aborted`.
A terminal `Err` can carry the object directly or under `cause`. If
`handle` or `cause.handle` resolves in the current task, the executor
rethrows the original JavaScript value, including primitives and plain
objects. Other terminal errors are thrown as decoded JSON. Redirect
rejections retain their structured HTTP error code and status.

Dropping a pending effect sends an abort notification. If it carries a
registered reason, the executor aborts the corresponding JavaScript
effect with the original value. Dropping a body releases its reader.
The executor frees either binding and releases its registry when the task
settles. With `asyncIterateRustTask`, advancing the iterator acknowledges
the previous emit, and `return()` or `throw()` aborts the task and
releases its effects.

Built-in HTTP codecs can emit adjacent content chunks in one bridge effect.
The JavaScript iterator delivers each chunk only on demand. For a batch, it
acknowledges the bridge effect when the consumer advances past the final chunk.
Rust waits for that acknowledgment before applying usage or finish evidence.

The shared SSE fixtures under `tests/fixtures/parity/sse/` replay through the
Native and WASM bindings and through the direct Cargo host over HTTP.
The provider HTTP task uses the same host for generation and JSON requests.
It keeps response body limits and attempt evidence across pulls. The host
supplies the exact JavaScript-serialized request bytes, callback results and
platform fetch implementation. Rust can call a custom translator for input
demand and output, or invoke a built-in codec directly. The parity records in
`tests/fixtures/parity/provider-http/` replay in Vitest and through TokioHost.
For a prepared call, the binding retains the encoded body in a Rust handle and
reuses it across attempts. The host retains the original serialization promise
while it is in flight and keeps the original body object available to request
observers.

Provider configuration and request policy use the synchronous private
`providerHttpPolicy` binding. Host callbacks borrow JavaScript values through
call-local handles, preserving property descriptor access, callback receivers,
shared values and the identity of thrown values. The standalone SSE task reads
typed arrays through an asynchronous host effect and emits frames under the
same pull protocol as generation. The policy fixtures replay through both npm
bindings and the Cargo host.

Configured HTTP connections validate public header layers before resolving
credentials. Rust orders the layers, starts auth schemes concurrently and
decides when to look up a catalog. For a cold catalog, Rust admits one leader,
lets other callers join the pending discovery and selects a new leader after
cancellation. The host holds the shared promise and the frozen model snapshot.

Sandbox uses synchronous Native and WASM bindings for policy decisions and
requests JavaScript locale comparisons when sorting paths. For the filesystem
fence, Rust returns the next resolver action and the host feeds its result
back. JavaScript owns the resolver promises and memoized layer resolution.
Resolver rejections propagate with their original identity. The host keeps
approval token identity in a weak registry and Rust decides expiry and
single-call consumption. Filesystem and process I/O stay in sandbox-node.

The decision runtime uses Core's `decisionPolicy` and `decisionTask` bindings. The
portable core validates decision rubrics and results, shapes the LLM, TypeSafe
and OpenAI Decisions requests, and selects retries and batch work. The host
passes calls to existing model adapters and providers, invokes credential and
accounting callbacks, and retains their JavaScript objects. Rust closes each
admitted HTTP attempt and retains reported usage when answer decoding fails.
The bridge can return runs of empty response chunks so Rust can enforce the
chunk limit without polling the host once per empty chunk. Cargo applications
can run the same tasks with `io::Host`. The JavaScript LLM decision task
requests one stream-consumption effect. It feeds each chunk to the shared Rust
validator before requesting another chunk, preserving early failure and cleanup.
Decision snapshots transfer own property descriptor facts in batches and Rust
validates and freezes the captured values. The TypeScript recordings under
`tests/fixtures/parity/decision/` run through both npm bindings and TokioHost.

A2A uses a companion binding for request and response policy. After a server task is
admitted, Rust sequences session acquisition, execution, failure reporting and release.
The host retains sessions, signals and published events. The effect bridge preserves
thrown values in fetch and application callbacks. Code Mode uses a Core task
to prepare guest code and shape execution results. The QuickJS worker executes the guest,
and the host invokes SDK tools when the guest calls them.

The MCP companion uses named host effects for startup candidates, guarded HTTP fetches,
operation deadlines, and cleanup. JavaScript owns transport objects, Web-standard URLs and bodies,
and user callbacks. Rust validates connection options, admits connect calls, and selects startup, redirect, OAuth
and close actions. The MCP server uses the Core runtime for SDK tool operations and returns results
through the same bridge. A2A and MCP integration records use Rust evidence policy and host logger,
clock and UUID effects. MCP parity records are in `tests/fixtures/parity/mcp/`.

The Copilot provider uses Core's provider HTTP bridge for token exchange,
model catalogs, OAuth device polling and bounded HTTP reads. Rust shapes the
catalog, selects the endpoint and dialect, classifies credential failures and
checks the token cache's source, expiry and exchange generation.
The JavaScript host retains the credential stores, caller-owned callbacks,
and shared promises, including the original object returned to coalesced
token callers. Offline Copilot recordings replay in Vitest and through
TokioHost.

The Codex and OpenAI provider facades use Core's endpoint policy surface
over the same provider HTTP bridge. Rust selects generation dialects,
normalizes Codex catalogs, orders credential refresh, and shapes OpenAI
embedding requests and results. JavaScript binds credential-store receivers,
converts Fetch and URL objects, and retains the original values used by public
callbacks and embedding validation. The endpoint policy surface requires Core
native ABI 16 or the corresponding WASM build.

The recordings under `tests/fixtures/parity/provider-codex/` and
`tests/fixtures/parity/provider-openai/` cover the Codex text stream, both
rounds of an agent tool call, and an OpenAI embedding batch with out-of-order
vectors. Vitest exercises the public adapters. The Cargo host test sends the
Rust-built requests over HTTP to a loopback server and compares the captured
bytes and results.

Standalone Codex usage and image requests share a Rust task that starts the
deadline before credential resolution, issues the HTTP request and classifies
redirect, status and bounded-body failures. JavaScript supplies the credential
store, Web Response metadata and cancellation settlement. The task decodes
image responses before returning them to the binding.

Anthropic and Gemini generation use the provider HTTP policy bridge for endpoint
configuration and their existing Rust wire codecs for generation. Gemini embedding
uses the same bridge for its batch route, request payload, and vector decoding.
Antigravity uses a Cloud Code codec in the provider HTTP stream task and exposes the
same translator to callers supplying their own SSE iterator. Its OAuth and discovery
tasks run with `io::Host`, including their HTTP deadlines and credential-store
callbacks. The JavaScript host retains store receivers, authorization object
identity, platform fetch, and callback exceptions.

The provider recordings in `tests/fixtures/parity/provider-{anthropic,gemini,antigravity}/`
are exercised by the npm bindings and the Cargo integration suite. TokioHost
runs the generation and project-discovery recordings against local HTTP fixtures.

Core observation validates and sanitizes events through synchronous named effects.
Rust controls traversal and redaction while the host retains JavaScript object
identity and provides bounded property access. The host combines selected
property reads with their value descriptions. Rust also identifies sanitized
events whose delivery privacy pass would produce the same data. Synchronous
processor, stage and span callbacks return exceptions through bridge handles.
Export acknowledgments and delivery deadlines run through the asynchronous host. The TypeScript
recordings in `tests/fixtures/parity/observation/` replay in Vitest and through
the Cargo host.

Core history commits journal positions, replacement generation, and byte totals
in batches. JavaScript retains the frozen payloads in numbered slots. Rust
validates content through synchronous host effects and plans image replacement
in journal order. The host reads JavaScript properties and invokes placeholder
factories, returning original exceptions through bridge handles.

The run ledger uses Rust to track open and terminal operations, accounting
limits, and run closure. The host retains span and report objects and drives
terminal delivery effects. The recordings under
`tests/fixtures/parity/{history,accounting}/` replay in Vitest and Cargo.

Memory transactions recheck admission after host calls that can reenter a write.
Rust also plans compaction, history admission, and image retention. The host
reads the original history entries and freezes published records.

The Core model runtime uses a Rust task for the call and attempt lifecycle. Retry and failover
dispatch through named host effects. During retry, a read also returns reasoning-prefix facts when
Rust requests them. Rust holds reasoning-prefix and progress references until the stream commits.
The host then pulls the original iterator for the rest of the call, preserving
chunk identity and backpressure. Retry waits use the host timer, and propagated host exceptions
keep their original values through bridge error handles. The runtime parity fixture runs the same
retry and failover sequence on both npm backends and through TokioHost.
[Runtime replay and callback wiring](../rust/host/tests/runtime_parity.rs)

Core tool calls use the private tool bindings. Rust returns argument tokens with
UTF-16 spans, checks tool schema bounds and output schemas, and drives parallel
segment starts. JavaScript materializes argument objects and owns tool receivers,
the result values, and SDK error classes. Tool bodies, approval requests, spill
writes and timers run through the host bridge. Parallel starts wait for
authorization in call order and leave original promises with the host for
ordered publication.

Core ABI 22 adds synchronous memory and skill policies. The JavaScript
dispatcher passes call-local handles for exceptions thrown by value getters
and iterators. Rust drives seed admission, memory key and objective planning,
skill manifest assembly, revision comparison, and prompt rendering. The host
retains objects and applies locale sorting. Skill provider and durable memory
store calls use named bridge effects and keep their original receivers and
results. The memory and skill recordings replay in Vitest and Cargo.
Objective and manifest reads apply the previous Rust admission decision before
advancing the JavaScript iterator.

Retry configuration and plugin transactions use synchronous named effects. Rust orders
plugin staging, setup, validation, commit, and rollback. The host retains adapters,
registration handles, middleware, and cleanup callbacks. Rust races raw adapter close
against a host timer, while the host preserves the original stream chunks.

WASM memory capacity and compaction state are saved as numeric snapshots between
calls. Each call frees its temporary Rust handle, including when a call throws or
the runtime has no finalization registry.

The Core team bindings add roster admission, slot reservation, member ordering, delegation
routing, and remote send sequencing. JavaScript retains sessions, transports,
promises, and the original remote results. Managed worker starts and progress
reports use synchronous effects to retain reentrant behavior. The seeded
recordings in `tests/fixtures/parity/team/` cover registration churn, remote sends,
and lifecycle decisions.

Core ABI 46 adds team timeline projection, progress ownership, collaboration-board
transitions, and managed model controls. Rust owns report cadence, active invocation
state, result paging, and follow-up admission. Rust also drives loop program and
slot scheduling, turn dispatch, hook deadlines, and recovery. The host retains
signals, timer callbacks, observation receivers, and live worker sessions. The
seeded team and loop recordings replay through the npm bindings and Cargo.

Core ABI 50 includes the managed-team policies. Rust validates batch reservations, chooses the
write-scope and batch result plans, tracks peer credits and delivery revisions, selects settlement
delivery, and bounds worker close with a shared host sleep. The host keeps live sessions, outcome
instances, promises, and abort listeners. The managed schedule and cancellation recordings replay
through both npm bindings and the Tokio host.

ABI 50 also adds composition embedding cache and retry scheduling, observation delivery
acknowledgments and checkpoints, turn setup, tool evidence reduction, and program wait state.
The host retains store and exporter receivers, callback errors, and public results. The seeded
recordings replay through the native and Wasm bindings and the Cargo host.

The testkit and observability companions use the Core private bridge. Rust orders
generation and embedding conformance checks and assembles reports. The host runs the
fixture and SDK calls and retains their original exceptions. Rust shapes
OpenTelemetry data, selects fetch retry delays, and drives IndexedDB staging,
batch assignment, and acknowledgment. JavaScript owns live database transactions
and dispatches each request inside its originating transaction. Rust sequences
Node journal recovery and delivery commits, including quarantine and acceptance
rollback. Each runtime JSONL journal keeps its stage and batch reservations,
segment rotation, sync scheduling, retention, and cursor in a Rust handle. The
Node host retains live file handles, promises, and abort listeners. Filesystem
validation and atomic cursor replacement run through named effects in Node and
TokioHost. Public errors retain the original filesystem and parsing causes. The recordings in
`tests/fixtures/parity/{observability-companions,testkit}/` replay through both npm
bindings and the Cargo host.

Core ABI 28 adds the turn lifecycle task. It drives model rounds, tool batches,
completion, recovery, and cleanup through named host effects. The JavaScript
host passes the caller's signal to model, tool, and hook operations and keeps
event delivery backpressured while the lifecycle settles. Rust schedules ordered
tool batches through the existing tool task, including exclusive calls, parallel
segment boundaries, and draining after preparation fails. The recordings in
`tests/fixtures/parity/agent-loop/` capture complete TypeScript runs for npm
replay. The TokioHost replay checks round and tool sequencing, model system
instructions, and the terminal results against those recordings.

The model round driver opens the provider iterator and starts one host pump for
the round. The pump retains the original chunks, waits for consumer demand, and
uses admission windows granted by Rust. This keeps individual deltas out of the
JSON task bridge. Rust owns stream limits, read and teardown deadlines, round
sequencing, and final retry decisions. Synchronous effects expose JavaScript
properties to validation and preserve thrown values.

The local wake, managed join, and managed worker drivers use the same task bridge
for session runs, idle waits, settlement publication, and lead synthesis. Rust
coordinates managed worker spawning and queue draining, while JavaScript holds
the live sessions and promises. TypeScript recordings for round projection,
worker settlement, queue draining, and draft reconciliation replay through npm
and the Cargo host.

Agent definition and lifecycle hooks use synchronous and asynchronous named effects.
Rust sequences session construction, resume, run admission, compaction, and hook
dispatch. JavaScript retains the session objects, callbacks, and their thrown
values. A single host effect drains each run iterator into the ordered public
event buffer. Rust verifies the terminal outcome and sequences publication.
The recordings in `tests/fixtures/parity/agent-definition/` include
session startup, close, and resume through TokioHost.

Core ABI 30 adds the composition policy, queue, and task bindings. Rust scans
provider and exporter declarations, resolves configured model targets, and
orders exporter readiness and shutdown. JavaScript retains source objects
and binds their original methods. The queue keeps admission, order and
eviction state in Rust and retains the corresponding event and run-record
objects in JavaScript. Each eviction is published before Rust rechecks
capacity, so observers can synchronously admit more work. Synchronous option
capture uses slots for JavaScript values and named effects for property reads and
callback capture. Runtime startup, shutdown, and memory persistence use named
host effects. Embedding registration computes the route and model indexes when
the topology changes so lookups can use the existing numeric binding. The
composition recordings replay through the npm bindings and the Cargo host.

Core ABI 32 includes the Node policy and task bindings. Auth routing, hook and
instruction policy, skill traversal, and MCP stdio request tracking use these
bindings. JavaScript provides Node streams, timers, HTTP/2, and filesystem adapters.
TokioHost provides filesystem effects for the Cargo replays. Sandbox companion
ABI 3 adds process-table parsing, usage sampling, and teardown policy.

Core leaf APIs use synchronous named effects for property reads, object identity, and callbacks.
Rust selects which facts to read and which values to retain. JavaScript reconstructs public
errors and keeps original thrown values in the synchronous effect registry. For observation
delivery, the flush task requests one exporter batch at a time, validates acknowledgments,
and supplies the original host error handle when recording a failure. The host retains the
exporter receiver, event objects, and deadline signal.
The executor supplies the error resolver only to callbacks registered to consume
error handles. Ordinary callbacks receive the payload and abort signal.
