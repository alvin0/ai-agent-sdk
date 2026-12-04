# Core ownership audit

This inventory follows the TypeScript SDK entry points to the current implementation. A Rust owner
means a normal caller reaches the shared crate through the selected native or WASM binding. The host
column identifies JavaScript effects and portable policy still implemented there. The inventory uses
call sites and shared policy implementations as evidence across the core and its companion packages.

Applications written in Rust can drive the same turn controller with an async host callback.
JavaScript chooses the backend at package load. Its compatibility paths cover unsupported native
targets, unavailable WASM, restrictive compilation policies, and selected persistent handles when
the host has no finalizer. Captured object paths also preserve JavaScript object access where the
public contract permits getters or proxies.
[Rust host](../rust/core/src/host.rs) · [Binding selection](rust-core.md) · [Binding surface](../packages/core/src/internal/rust-runtime/index.ts)

The Core ABI 2 `ai-agent-sdk-core` archive passed 158 unit tests and three host integration tests
offline with the four wire and three companion features enabled. A standalone Cargo package depended on that extracted
crate, passed the same host ordering, error identity and cancellation tests, and ran an async turn
example that also exercised skill activation, A2A stream limits, MCP catalog selection and
sandbox authority narrowing. The archive was 80,849 bytes with SHA-256
`b512a1b85a3be67938f8139629f5dbccd527358ab3a508d224d3bd32e6c7fd31`.
[Direct host fixture](../rust/core/tests/host.rs) · [Wire features](../rust/core/Cargo.toml)

## Agent runtime

Paths below are relative to `packages/core/src/agent`.

| Folder | Shared Rust on the SDK path | JavaScript boundary and remaining policy |
| --- | --- | --- |
| `a2a` | Uses the same team implementation as the current team entry point. | `index.ts` is a compatibility re-export. The A2A wire implementation lives in its companion package. [Barrel](../packages/core/src/agent/a2a/index.ts) |
| `accounting` | Validates and folds counters, saturates attempt and run budgets, selects usage and delivery dispositions, and aggregates captured usage coverage and operation statuses. | `RunLedger` retains reports, spans, error objects and observer/estimator callbacks. JS constructs public support reports and reads arbitrary reports through the compatibility path. [Call recording](../packages/core/src/agent/accounting/ledger.ts) · [Rollup adapter](../packages/core/src/agent/accounting/usage-rollup.ts) · [Rust rollups](../rust/core/src/accounting/rollup.rs) |
| `context` | Decides when to resync, retain, adopt a revision, retract, reject oversized content or write. Facts are read in original short-circuit order. | Resolvers, UTF-8 sizing, history generations, surface-node selection, warnings and write fallback remain on the host. [Reconciler](../packages/core/src/agent/context/section.ts) · [Rust decisions](../rust/core/src/context_section.rs) · [Parity fixture](../packages/core/fixtures/shared/context-section.js) |
| `define` | Queued input admission and eligibility, terminal claim between natural completion and sealing, legacy skill-restore disposition, and validation of agent definition and captured session runtime bounds. | Session objects, snapshots, external history views, history writes, hooks, signal checks and finalization promises stay on the host. Rust identifies outstanding user input in SDK-owned history through ordered, short-circuit reads. JavaScript captures option fields and constructs public errors. [Definition policy adapter](../packages/core/src/agent/define/definition-policy.ts) · [Session configuration](../packages/core/src/agent/define/session/config.ts) [Outstanding input](../packages/core/src/agent/define/session/outstanding-input.ts) [Session input](../packages/core/src/agent/define/session/input-state.ts) · [Run handle](../packages/core/src/agent/define/session-run-handle.ts) · [Skill restore](../packages/core/src/agent/define/session/skills.ts) · [Snapshot validation](../packages/core/src/agent/define/session/validation.ts) |
| `history` | Transactional validation indexes, metadata checks for detached history events, surface projection, historical assistant tool IDs and latest raw task position, tool pairing for trusted history projections, and image prune windows, persisted-first budget allocation and receipt accounting. | The host holds frozen message and event payloads, clone and size checks, and placeholder callbacks. The steering query uses the committed array position and preserves the live scan for public history overrides, mutable inherited discriminators and older carriers. A detached append that exceeds the cumulative byte budget validates on a fork to preserve first-error precedence. JavaScript carries out image-retention storage transactions. [History admission](../packages/core/src/agent/history/history.ts) · [Detached event policy](../rust/core/src/history/event_validation.rs) · [Journal indexes](../packages/core/src/agent/history/journal-indexes.ts) · [Tool pairing](../packages/core/src/agent/history/normalize.ts) · [Image retention](../packages/core/src/agent/history/image-retention.ts) |
| `loop` | Turn sequencing, round disposition, tool/step admission, tool and token reminder thresholds, captured turn-bound validation, finalization policy, repeat detection, and historical duplicate tool-ID lookup. | The host advances provider iterators, calls tools and hooks, publishes reminder text and history entries, and handles teardown. Rust chooses the step reminder, duplicate occurrences, phase boundaries, and answer selection. JavaScript reads live block properties and preserves kept block identity. [Turn driver](../packages/core/src/agent/loop/turn/rust-lifecycle.ts) · [Reminder policy](../rust/core/src/execution/reminders.rs) · [Token and step reminders](../packages/core/src/agent/loop/turn/budget-reminders.ts) · [Content processing](../packages/core/src/agent/loop/turn/content.ts) |
| `memory` | Capacity and IDs, pinned memory priority, UTF-16 render windows, compaction settings and prefix/budget/worth, post-compaction pressure cooldown and overflow recovery, stored tool-result prune windows, detached summary replay windows and argument replacement, and token estimation over captured messages. | JS retains store and model callbacks, the original log, Unicode measurement and string slicing, and replacement message construction. Stored pruning uses code-point counts, while replay and token estimation use host lengths. Arbitrary getter-backed messages, caller budget objects and custom reducers retain the compatible JS paths. [Pinned render plan](../rust/core/src/memory/render.rs) · [Compaction](../packages/core/src/agent/memory/compaction.ts) · [Stored tool pruning](../packages/core/src/agent/memory/surface-compaction.ts) · [Replay adapter](../packages/core/src/agent/memory/summary-replay-windows.ts) · [Rust windows](../rust/core/src/memory/compaction_windows.rs) · [Estimator](../packages/core/src/agent/memory/token-estimator.ts) |
| `mode` | Deep continuation, completion and progress gates, draft holding/restore and terminal answer directives. | User-input broker promises, controls, prompts and answer objects stay on the host. It still applies marker/text transformations and interprets broker outcomes. [Mode policy](../packages/core/src/agent/mode/support/policy.ts) · [Answer policy](../packages/core/src/agent/mode/support/answer-policy.ts) · [Input broker](../packages/core/src/agent/mode/run-agent-input.ts) |
| `skill` | Catalog admission checks duplicate IDs, count and bytes. Rust directs stale-load activation and ordered restore outcomes, and compares detached, bounded runtime-provider locator facts in one batch. | JS retains provider and resource calls, receiver and exception semantics, snapshot identity and locale-sensitive ordering. Legacy provider locators and metadata with arbitrary getters, proxies or cycles retain the original JS comparator. [Admission](../packages/core/src/agent/skill/catalog-discovery.ts) · [Catalog](../packages/core/src/agent/skill/catalog.ts) · [Revision comparison](../packages/core/src/agent/skill/catalog-equality.ts) · [Rust activation and restore](../rust/core/src/skill_activation.rs) |
| `team` | Mailbox retention/reservation, dependency and wait graphs, task transitions, worker/capacity and write-scope decisions, synthesis retry limits, outcome claims, managed report budgets, wake coalescing, progress expiry and retries, spawn queue order, dependent release and batch completion. [Managed scheduling](../rust/core/src/interop/managed_team.rs) | Worker objects, network clients, waiters, aborts, reentrant notifications and reports stay on the host. JavaScript schedules the flush and holds the original payload and callback identities. [Coordination](../packages/core/src/agent/team/team-coordination.ts) · [Managed lead](../packages/core/src/agent/team/managed-lead.ts) · [Settlements](../packages/core/src/agent/team/managed-settlements.ts) |
| `tool` | Before/after policy disposition and approval replies, scheduling/budgets from the turn, output windows and captured schema/evidence decisions. | JS retains the tool functions, parsing and interceptor/error objects, approval promises, and sanitized result shape. The broker's pending-request registry and nested invocation/evidence construction remain TypeScript. [Permission adapter](../packages/core/src/agent/tool/permission.ts) · [Approval broker](../packages/core/src/agent/tool/approval.ts) · [Output schema](../packages/core/src/agent/tool/output-schema-validation.ts) |
| `trace` | Rust indexes exact span IDs, resolves a new span's parent and routes end events to the latest matching start. | JavaScript owns the clock, timestamp parsing, span fields, attachment to the output tree and detached result objects. [Trace projection](../packages/core/src/agent/trace/trace.ts) · [Rust trace index](../rust/core/src/trace_index.rs) |

## Other core source folders

Paths below are relative to `packages/core/src`.

| Folder | Ownership evidence |
| --- | --- |
| `async` | `waitForSettlement` observes host promises and uses the host event loop. [Settlement](../packages/core/src/async/settlement.ts) |
| `capability` | Own-data reflection, captured receivers, AbortSignal validation and proxy behavior belong to JS. Fixed size bounds are portable facts after capture. [Data capture](../packages/core/src/capability/common/data.ts) |
| `composition` | Rust owns operation leases/quiescence, catalog freshness and revisions, embedding admission/planning, usage coverage, ordered token sums and unique input accounting, exporter scheduler/budget decisions, and explicit/default model resolution from captured provider routes. Provider/plugin construction, provider topology projection, memory persistence calls, payload caches and timers remain on the host. [Lifecycle](../packages/core/src/composition/lifecycle/operations.ts) · [Catalog cache](../packages/core/src/composition/model-catalog/cache-policy.ts) · [Embedding planner](../packages/core/src/composition/embedding/planner.ts) · [Queue scheduler](../packages/core/src/composition/queue/scheduler-policy.ts) · [Model selection](../packages/core/src/composition/provider/model-selection.ts) |
| `contract` | Shared retry decisions and backoff attach to the existing TypeScript policy and adapter interfaces. Public signatures and defaults remain in the host modules. [Retry policy](../packages/core/src/contract/retry-policy.ts) · [Model adapter](../packages/core/src/contract/adapter.ts) |
| `embedding` | Composition calls the Rust batch planner. Declared dimensions, request shape, truncation policy and numeric token ceilings reach shared Rust through lazy facts or bounded batches. JS retains purpose/item projection, profile identity, estimator calls, vector accessor semantics, warning construction and error shape. Rust folds captured usage from the normal driver. [Usage reducer](../rust/core/src/embedding/usage.rs) Rust validates result cardinality, vector dimensions and index bounds as JavaScript reads the provider arrays. [Request policy](../packages/core/src/embedding/request-policy.ts) · [Validation](../packages/core/src/embedding/validation.ts) · [Profiles](../packages/core/src/embedding/profile.ts) |
| `errors` | Constructs public JS error classes and retains thrown-value and cause identity. Normalized diagnostic-code classification can be ported independently of object reads. [Failure shape](../packages/core/src/errors/failure.ts) · [Thrown values](../packages/core/src/errors/thrown-value.ts) |
| `http` | HTTP attribution, headers and caller credential objects stay in the SDK host. The API-key string checks are portable, with JS error construction. [API-key validation](../packages/core/src/http/api-key.ts) · [Attribution](../packages/core/src/http/attribution.ts) |
| `internal` | Private ABI, optional fallback selection, delivery-budget and lease adapters. Rust state sits behind these interfaces while the adapters keep finalization and array ownership. [Binding contract](../packages/core/src/internal/rust-runtime/index.ts) · [Lease adapter](../packages/core/src/internal/rust-runtime/lease-state.ts) |
| `logging` | TypeScript logger interfaces used to call the existing host log sinks. [Logger contracts](../packages/core/src/logging/types.ts) |
| `message` | JS constructors, snapshots, branded IDs and content identity remain here. Some content projection decisions can be planned using metadata and returned as original block indexes. [Messages](../packages/core/src/message/message.ts) · [Projection](../packages/core/src/message/projection.ts) |
| `observability` | The standalone bus uses Rust for count/byte admission, priority eviction, batch-prefix sizing, exporter eligibility and failure settlement decisions. JS still selects pending entries by exporter and target ID, invokes exporters, applies policy to queue entries, and owns deadlines, health callbacks and telemetry projection. [Queue budget](../packages/core/src/observability/bus-queue.ts) · [Batch selection](../packages/core/src/observability/bus-batch.ts) · [Delivery](../packages/core/src/observability/bus-delivery.ts) · [Rust scheduler](../rust/core/src/delivery/scheduler.rs) |
| `observation` | Rust validates, normalizes, adds and merges usage counters and chooses coverage from ordered host facts. It classifies secret/content keys and approved header names for eligible keys. JS retains capture receipts, generic envelopes, correlation IDs, key normalization, redaction traversal and byte/shape limits. [Usage counters](../packages/core/src/observation/usage.ts) · [Coverage decisions](../packages/core/src/observation/usage-coverage-policy.ts) · [Receipts](../packages/core/src/observation/port.ts) · [Privacy capture](../packages/core/src/observation/privacy.ts) · [Rust key classification](../rust/core/src/observation_keys.rs) |
| `platform` | `createRuntimePlatform` captures clock, random, AbortController and timer capabilities. `RuntimeResources` owns host cleanup. [Platform adapter](../packages/core/src/platform/adapter.ts) · [Resources](../packages/core/src/platform/resources.ts) |
| `plugin` | Plugin registration and lifecycle type contracts. Runtime setup/disposal invokes original JS plugin instances. [Registration type](../packages/core/src/plugin/provider-plugin.ts) · [Plugin host](../packages/core/src/runtime/registry-plugin.ts) |
| `primitives` | Brands, snapshots, freezing and encoding use the JS representation. Background drain uses Rust delivery budgeting around host callback work. [Snapshot](../packages/core/src/primitives/snapshot.ts) · [Background drain](../packages/core/src/primitives/background-drain.ts) |
| `runtime` | Retry/backoff, failover ordering and default failure classification, reasoning-prefix commitment, attempt sequence and usage attribution use shared Rust. Model limit precedence and round disposition use facts captured at the original getter checkpoints. [Retry stream](../rust/core/src/retry_stream.rs) · [Model limits](../rust/core/src/model_limits.rs) Rust checks staged route occurrences and selects configured models. A host-owned map handles live registry occupancy, insertion order and adapter identity. JavaScript owns provider callbacks, atomic publication, plugin rollback, topology listeners, dispatch, replay objects and exception identity. [Failover routes](../packages/core/src/runtime/failover-routes.ts) · [Attempts](../packages/core/src/runtime/model-call-attempts.ts) · [Route registration](../packages/core/src/runtime/registry-routes.ts) · [Rust registry and model precedence](../rust/core/src/registry_topology.rs) |
| `stream` | Rust handles admission, limits and block selection. JS keeps asynchronous iterator pull/backpressure, clocks, aborts and assembly closure tied to the original block objects. [Admission](../packages/core/src/stream/admission.ts) · [Assembler](../packages/core/src/stream/assembler.ts) · [Idle timeout](../packages/core/src/stream/idle-timer.ts) |
| `support-safe` | Public metadata-only diagnostic shape and fixed empty coverage object. [Support error](../packages/core/src/support-safe/error.ts) |

The root `index.ts`, `agent-public.ts`, `memory.ts`, `provider.ts`, `skills.ts` and `tools.ts`
are SDK facades. They keep TypeScript's type inference and the existing import paths.
[Core facade](../packages/core/src/index.ts) · [Agent facade](../packages/core/src/agent-public.ts)

## Companion packages

- The four protocol packages select separately built Rust wire policies on supported normal
  consumers. Their TS translators still capture upstream events and construct request and output
  objects. Rust selects groups at the codec’s request boundaries. Each codec builds its provider payloads from live JavaScript values, including Responses request content, Chat arguments, Anthropic request blocks and Gemini replay records. [Request grouping](rust-wire-request-plans.md) [Wire features](../rust/core/src/wire.rs) · [Responses](../packages/protocol-responses/src/request-content.ts) · [Chat](../packages/protocol-openai-chat-completions/src/serialize.ts) · [Anthropic](../packages/protocol-anthropic-messages/src/request-blocks.ts) · [Gemini](../packages/protocol-gemini-interactions/src/serialize.ts)
- `provider-openai`, `provider-anthropic`, `provider-gemini`, `provider-codex`,
  `provider-copilot` and `provider-antigravity` plug into the shared registry, retry, failover and
  attempt policies. They still contain endpoint, model, dialect and provider-specific projections
  alongside network, credential and upstream client integration. `provider-http` retains its
  Fetch/SSE transport. `provider-typesafe` and `decision-adapter` retain external client and schema
  integration. [Provider HTTP](../packages/provider-http/src/base/transport.ts) · [Codex integration](../packages/provider-codex/src/index.ts) · [Decision adapter](../packages/decision-adapter/src/index.ts)
- The MCP client uses Rust for catalog selection and reconnect decisions. Its HTTP and Node stdio adapters
  retain transport, timers, authentication, provider objects and asynchronous publication. A2A uses Rust
  for stream admission and result precedence. The host holds A2A messages, tasks, observers and the iterator.
  [MCP policy](../rust/core/src/mcp.rs) · [A2A policy](../rust/core/src/a2a.rs)
- Sandbox uses Rust for authority narrowing, ordered grant intersection and resource breach priority.
  JavaScript provides normalized paths and their ordering, owns minted approval identity, and performs
  filesystem checks and OS enforcement. Authentication, instruction discovery and filesystem skills
  retain their OS integrations.
  [Sandbox policy](../rust/core/src/sandbox.rs) · [Sandbox host](../packages/sandbox-node/src/index.ts)
- `observability-browser`, `observability-fetch`, `observability-node` and
  `observability-otel` remain exporter/transport adapters. Their common SDK delivery decisions
  are covered in the core rows above. `testkit` retains TS fixtures and test adapter interfaces.
  [Fetch exporter](../packages/observability-fetch/src/index.ts) · [OTel integration](../packages/observability-otel/src/index.ts) · [Testkit](../packages/testkit/src/index.ts)

## Compatibility boundaries

1. JS reads live round blocks, preserves property access order when spreading or omitting a tool call,
   and applies strings and object identities to the selected items. Detached history events use the
   Rust metadata policy. External history and dynamic session snapshots preserve the original
   property reads and exception order.
   [Round content](../packages/core/src/agent/loop/turn/content.ts) · [History metadata](../packages/core/src/agent/history/event-metadata.ts)
2. Registry preflight checks staged string occurrences in a scoped Rust index as the host advances
   the foreign iterator. Registration callbacks can reenter the registry. The host map retains live
   lookup, adapter identity and rollback. The raw Rust topology binding remains available.
   [Registration](../packages/core/src/runtime/registry-routes.ts) · [Occurrence index](../rust/core/src/history/assistant_tools.rs) · [Host map](../packages/core/src/runtime/registry-topology.ts)
3. Embedding vectors may expose custom iterators or getters. The host checks their values in order
   and passes the count, width or index facts to Rust. Team results use opaque outcome identities for
   claim and release. JavaScript retains worker objects, receipt delivery, timers and promises.
   [Embedding validation](../packages/core/src/embedding/validation.ts) · [Team results](../packages/core/src/agent/team/managed-settlement-policy.ts)
4. Provider-specific payload construction, tool schema traversal over JavaScript objects and
   normalization of MCP result payloads still run in their host packages. The package inventory
   identifies the individual mappings and integrations.
   [Package inventory](rust-package-audit.md) · [Codec request boundaries](rust-wire-request-plans.md)

The four codec packages and the MCP and A2A integrations use private bindings. Their packed
compatibility gate installs the original TypeScript Core 0.1.19 from commit `65bdc1d` within
the published `^0.1.19` peer range. The codec gate also installs each original TypeScript codec
with Rust-backed Core. Core 0.1.18 remains a historical benchmark baseline. npm rejects that
version with current codec, MCP, and A2A packages because it falls outside their peer range.
Sandbox can install on its own. A2A has a Node entry and privately ships its Node WASM fallback.
MCP and sandbox also ship browser and workerd facades.
[A2A fixture](../packages/a2a/fixtures/node/smoke.mjs) · [MCP fixture](../packages/mcp/fixtures/standards/smoke.mjs) · [Standalone sandbox fixture](../packages/sandbox/fixtures/packed/smoke.mjs)

The sandbox adapter bounds a single Rust call to 1,024 layers, 4,096 UTF-16 units per path
and 262,144 units across comparison keys. Larger policies use the existing TypeScript grant
calculation. A2A stream handles and MCP generation handles use their TypeScript state when
the WASM host lacks a finalizer. Stateless MCP catalog selection still uses the Rust binding.
[Grant planner](../packages/sandbox/src/grant-plan.ts) · [A2A handle selection](../packages/a2a/src/internal/rust-runtime/index.ts) · [MCP handle selection](../packages/mcp/src/internal/rust-runtime/index.ts)

Runtime, package, quality and performance evidence is tracked separately.
[Core distribution](rust-core.md) · [Baseline and measured results](rust-baseline.md)
