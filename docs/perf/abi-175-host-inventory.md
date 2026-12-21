# ABI 175 handwritten core inventory

The share counter reports 11,485 lines in 144 handwritten modules. Paths are relative to `packages/core/src/`, with `@` abbreviating `internal/rust-host/`. The 174 and 175 columns use the unchanged project counter. Of the 175 total, 851 lines belong to top-level imports and re-exports, and 751 to top-level interfaces and type aliases. These two columns count individual TypeScript statements. Local types and function signatures remain part of the other lines.

A file can require JavaScript and still contain portable decisions. Mixed files (8080 lines) include both. Host files (2166) use JS platform or identity semantics. Bridge files (499) forward calls or bind methods. The parallel wire scope (740) is counted and unchanged. This inventory gives the reason for each host dependency and identifies outstanding work. It does not establish a minimum line count.

| File | 174 | 175 | Imports and re-exports | Type declarations | Area | Host dependency and outstanding work |
|---|---:|---:|---:|---:|---|---|
| `@run-engine-session.ts` | 886 | 885 | 65 | 75 | Mixed | Owns session references, the live adapter, cancellation, memory, journals and observer promises. Request and trace fields now come from the catalog. Rust selects the catalog, dynamic instructions and stream ownership. Eligibility, lifecycle cleanup and journal routing remain mixed. |
| `@run-engine-effects.ts` | 878 | 832 | 47 | 10 | Mixed | Retains callables, opaque arguments, thrown values, timers and in-flight work. Rust now decides post-tool retention, input rejections and tool error mapping. Spill receipt validation is in Rust. Callback scheduling, pending settlement and some abort decisions remain. |
| `@run-managed-team.ts` | 795 | 782 | 43 | 0 | Mixed | Holds actual session factories, deliveries, event subscribers and abort controllers. Worker limits and visibility projections are generated. Rust selects teardown, wake order, inheritance, template and observer strategies. Roster reuse, scheduling and worker close still mix with live callbacks. |
| `@run-turn-port.ts` | 404 | 403 | 48 | 18 | Mixed | Opens published turn and history handles and captures tool and adapter objects. Admission, unrecognized option checks and terminal cleanup remain mixed. |
| `@run-team-sessions.ts` | 364 | 358 | 14 | 44 | Mixed | Queues promise resolvers and pending timers and correlates member publications. Command encoding is generated. Shares publication routing with sessions. Batch validation, wake subscriptions and member admission remain. |
| `@run-engine-model.ts` | 321 | 316 | 20 | 29 | Mixed | Reads live provider iterators and cancels pending reads. The stage catalog supplies output tags and the batch limit. Rust selects direct adapter and transport eligibility. Report fallback remains mixed. |
| `@run-engine-compaction.ts` | 290 | 291 | 35 | 37 | Mixed | Invokes summarization, hooks and persistence. Rust selects metadata reuse. Rust selects the summary generation limit. Request byte guards, setup and recovery still mix with host effects. |
| `@run-linked-team-effects.ts` | 288 | 287 | 15 | 20 | Mixed | Holds attached sessions, bound transport callbacks and pending send promises. Peer and message projections are generated. Wake and cancellation sequencing remain mixed. |
| `@run-host-executor.ts` | 262 | 262 | 9 | 22 | Mixed | Receives callback batches and holds live promises, streams, signals, sinks and opaque errors. Shares receipt submission. Per-domain packet dispatch and suspension remain in JS. |
| `composition/embedding/call-driver.ts` | 221 | 221 | 24 | 11 | Wire | Calls embedding adapters and manages abortable batches. The embedding worker owns batch and retry behavior. |
| `@run-worker-setup.ts` | 202 | 202 | 6 | 32 | Mixed | Constructs user factory inputs and retains created sessions. Hook inheritance, guard defaults and specialty merging need a worker configuration plan. |
| `@run-tool-policy.ts` | 201 | 201 | 8 | 10 | Mixed | Invokes permission, interception and broker callbacks and retains opaque replacement arguments. Rust enums supply the wire types. Rust validates approval results. Replacement handling still includes JS decisions. |
| `@run-program-host.ts` | 183 | 183 | 12 | 13 | Mixed | Binds live nested tool and agent capabilities to a program generation. Generation validity and grant checks could use Rust tokens. |
| `@run-lifecycle-wave.ts` | 181 | 181 | 5 | 33 | Mixed | Calls lifecycle matchers and handlers, retaining promise and exception identity. Projection, match and failure rules can use richer lifecycle descriptors. |
| `@run-observation-effects.ts` | 174 | 174 | 6 | 21 | Mixed | Starts observers, retains callback receipts and exposes correlation objects. Receipt normalization is a candidate for generated projections. |
| `@run-engine-stream.ts` | 161 | 161 | 9 | 0 | Host | Connects the Rust event queue to asynchronous JS readers, pending batch wakeups, iterator return and cancellation. |
| `@run-tool-around.ts` | 156 | 156 | 9 | 12 | Mixed | Provides a callable continuation for user interceptors. Reentry semantics and result classification need explicit receipts. |
| `@run-engine-tools.ts` | 155 | 155 | 11 | 18 | Mixed | Runs JSON.parse, user parse, concurrency, execute, render and metadata callbacks. Rust maps admission errors. Execution failure classification, rendering and context normalization remain. |
| `@run-lead-synthesis.ts` | 154 | 154 | 6 | 18 | Mixed | Calls the lead model using live session and stream handles. Synthesis request shaping and recovery still need a Rust plan. |
| `@history-batch.ts` | 153 | 153 | 6 | 0 | Mixed | Reads own descriptors, prototypes and JS string and number representations for history replay. Message shape and replay eligibility checks can be specified. |
| `@drive-managed-member.ts` | 144 | 147 | 23 | 0 | Host | Drives the member handle across promise completion, event delivery and release of retained worker references. |
| `@run-memory-store-effect.ts` | 145 | 145 | 6 | 22 | Mixed | Invokes arbitrary memory store implementations. Snapshot validation and committed version interpretation are still implemented here. |
| `@run-program-port.ts` | 138 | 138 | 13 | 46 | Mixed | Binds nested tools and retained results to a program handle and invokes the generated child executor. Source generation, bypass eligibility and final result error mapping remain mixed. |
| `@run-model-cursor.ts` | 121 | 121 | 1 | 4 | Host | Owns the live provider cursor and in-flight next and return promises, including interruption of pending reads. |
| `embedding/result-transport.ts` | 109 | 109 | 4 | 5 | Wire | Reads JS vector values and width information. Embedding result validation belongs to the wire worker. |
| `agent/tool/single-dispatch.ts` | 108 | 108 | 9 | 7 | Mixed | Keeps prepared callable references and timeout signals for single invocations. Capture and outcome projections could share the tool descriptors. |
| `@run-team-member-effects.ts` | 97 | 97 | 2 | 18 | Host | Attaches per-member capabilities, dispatches worker effects and releases host references. |
| `@tool-admission.ts` | 93 | 93 | 8 | 0 | Mixed | Reads own tool fields and methods in observable order. Flag, field and schema limit checks could come from one ingress schema. |
| `@registry-route-store.ts` | 91 | 91 | 3 | 12 | Mixed | Retains adapter objects in a named registry. Key encoding and route update rules could share a registry descriptor. |
| `@local-observation.ts` | 91 | 91 | 9 | 6 | Host | Associates observer identities with local diagnostic queues and callback ports using weak references. |
| `agent/tool/preparation-effects.ts` | 90 | 90 | 6 | 17 | Mixed | Stores preparation callbacks by identity. Error classification and detail construction can use the same schema as invocation failures. |
| `@run-usage-estimator.ts` | 90 | 90 | 5 | 10 | Mixed | Calls user estimators and owns asynchronous deadlines. Usage counter validation remains a separate projection. |
| `@run-event-iterator.ts` | 89 | 89 | 1 | 8 | Host | Implements the event iterator and pending next, return and rejection behavior for JS consumers. |
| `@history-host.ts` | 87 | 87 | 17 | 2 | Mixed | Creates JS history journal handles and callback hooks. Limit projection and commit facts can share admission descriptors. |
| `@initial-history.ts` | 81 | 81 | 8 | 3 | Mixed | Captures initial history once by object identity. Admission and reuse rules could be driven by a Rust receipt. |
| `@grant-admission.ts` | 80 | 80 | 4 | 1 | Mixed | Reads grant descriptors and callable references. Allowed fields and nested grant normalization can share an ingress schema. |
| `@run-engine-registry.ts` | 79 | 79 | 8 | 7 | Host | Associates user registries and adapter references with the correct host lookup and transport methods. |
| `agent/tool/schema-snapshot.ts` | 78 | 78 | 3 | 0 | Wire | Captures property order and snapshot identity for bounded tool schemas. The wire worker owns this path. |
| `@run-team-progress.ts` | 77 | 77 | 7 | 9 | Host | Connects progress notifications to outstanding team waits and their subscribers. |
| `@route-admission.ts` | 75 | 75 | 4 | 7 | Mixed | Reads registry entries and preserves user object references. Route key and state validation can share a typed ingress schema. |
| `@run-team-catalog.ts` | 74 | 74 | 7 | 4 | Mixed | Attaches catalogs to session identity. Team control decoding and catalog projection are SDK data work. |
| `@run-pipeline-timer.ts` | 74 | 74 | 5 | 1 | Host | Arms and clears host timers and propagates abort to live pipeline operations. |
| `@run-engine-history.ts` | 71 | 71 | 8 | 4 | Host | Links the caller's history object and its methods to an owned journal handle. |
| `@run-lifecycle-admission.ts` | 69 | 69 | 6 | 5 | Mixed | Invokes lifecycle capabilities and delivers the projected payload. Support checks and end effects can share lifecycle descriptors. |
| `@run-team-board.ts` | 67 | 67 | 9 | 3 | Mixed | Exposes the board to JS participants. Board receipt shaping can share team command schemas. |
| `@run-hook-timing.ts` | 65 | 65 | 3 | 7 | Mixed | Awaits hooks under a host timer. Timing option validation belongs with admission. |
| `primitives/snapshot.ts` | 64 | 64 | 1 | 0 | Wire | Traverses detached JS graphs and freezes snapshots in the wire worker's plain-value path. |
| `@run-team-control-effects.ts` | 64 | 64 | 5 | 7 | Host | Performs issued team control operations against live JS capabilities and their pending promises. |
| `primitives/json-check.ts` | 63 | 63 | 1 | 0 | Wire | Examines JS value kinds and properties for lossless JSON and clone support in the wire path. |
| `@run-tool-deadline.ts` | 62 | 62 | 5 | 5 | Host | Combines caller cancellation with tool-specific timers and releases listeners after settlement. |
| `composition/embedding/input-transport.ts` | 61 | 61 | 5 | 2 | Wire | Captures heterogeneous JS embedding input and parts into transport buffers. |
| `@run-context-section.ts` | 56 | 56 | 4 | 9 | Mixed | Calls context providers by registration identity. Section acceptance and state normalization could be encoded in receipts. |
| `composition/embedding/planner-host.ts` | 55 | 55 | 5 | 0 | Wire | Measures JS text and transfers embedding requests to the planner. |
| `@run-model-input.ts` | 54 | 54 | 5 | 0 | Mixed | Measures encoded byte widths with TextEncoder and preserves supplied schemas. Stage overrides and sizing order are generated. Tool insertion order and width aggregation remain in JS. |
| `@run-engine-memory.ts` | 54 | 54 | 7 | 0 | Host | Exposes linked memory methods while preserving live store references. |
| `@run-turn-input.ts` | 53 | 53 | 6 | 11 | Host | Binds caller input injection and pending question snapshots to the correct active turn. |
| `@run-engine.ts` | 53 | 53 | 6 | 0 | Mixed | Reads invocation options and checks engine support including trace, usage and pruning. These are admission rules that should come from Rust. |
| `@run-model-transport.ts` | 50 | 50 | 8 | 2 | Host | Binds the stream transport to a live adapter and exposes its clock and stream callbacks. |
| `@run-entropy.ts` | 50 | 50 | 2 | 0 | Mixed | Reads platform randomness. Attempt limits and identifier formatting could be compiled from a shared identifier schema. |
| `@run-tool-after.ts` | 48 | 48 | 4 | 3 | Mixed | Invokes review callbacks. Outcome shaping can share tool result descriptors. |
| `internal/rust-runtime/delivery-policy.ts` | 45 | 45 | 1 | 6 | Mixed | Binds the Rust delivery policy table. Offsets, action codes and table length can come from its producer. |
| `@run-program-capabilities.ts` | 45 | 45 | 7 | 0 | Mixed | Reads program tool references. Selector and capability facts could be emitted from the grant schema. |
| `@observation.ts` | 45 | 45 | 5 | 0 | Bridge | Resolves observation bindings and forwards tasks, effects and host timestamps. |
| `agent/trace/trace-index.ts` | 44 | 44 | 3 | 5 | Mixed | Maintains an identity-sensitive trace lookup. Direct ID length and root selection are index policy. |
| `embedding/item-scan.ts` | 43 | 43 | 3 | 0 | Wire | Reads text values from embedding items in the wire worker's empty and oversize scans. |
| `@composition.ts` | 42 | 42 | 4 | 0 | Bridge | Binds composition receivers and forwards scalar, task and batch calls. |
| `agent/loop/event-host.ts` | 40 | 40 | 1 | 1 | Host | Resolves waiting JS consumers and retains event object identity until dequeued. |
| `@run-team-setup-batch.ts` | 40 | 40 | 0 | 8 | Host | Coalesces independently settling worker factory promises in a microtask and correlates their resolvers with Rust receipts. |
| `@run-team-receiver.ts` | 40 | 40 | 4 | 1 | Host | Stores receiver attachments and caller options by team identity. |
| `@run-effect-driver.ts` | 40 | 40 | 0 | 1 | Host | Collects ordered results from synchronous or asynchronous JS effects and races pending replies against abort. |
| `@run-user-input-effect.ts` | 39 | 39 | 3 | 5 | Host | Calls the user input handler with its live signal and forwards the settled response. |
| `@run-history-handle.ts` | 39 | 39 | 6 | 1 | Host | Links history wrappers and caller snapshot implementations using object identity. |
| `@run-program-question.ts` | 38 | 38 | 7 | 6 | Host | Exposes the nested program question capability and settles its pending input request. |
| `@run-turn-accounting.ts` | 37 | 37 | 3 | 0 | Mixed | Projects turn accounting into public values. Field and error projections could use a receipt schema. |
| `@run-work-clock.ts` | 36 | 36 | 1 | 3 | Mixed | Reads the host clock. Work limit selection and conversion can be Rust-owned. |
| `@run-ready-mailbox.ts` | 36 | 36 | 0 | 0 | Host | Wakes JS promise waiters when a member becomes ready. |
| `stream/abort-race.ts` | 35 | 35 | 0 | 0 | Host | Races JS promises against AbortSignal and removes listeners when settled. |
| `composition/delivery/event.ts` | 35 | 35 | 5 | 0 | Mixed | Associates immutable delivery objects with prepared byte counts. Reuse checks could come from a delivery schema. |
| `agent/tool/errors.ts` | 35 | 35 | 4 | 7 | Mixed | Constructs the public ToolError prototype and calls renderers. Codes and disposition can be generated. |
| `@run-session-call-config.ts` | 35 | 35 | 5 | 1 | Mixed | Reads session call overrides and property presence. Resolution and precedence can join the option schema. |
| `@policy.ts` | 35 | 35 | 0 | 4 | Bridge | Calls synchronous policy exports and host effects with the active runtime. |
| `@run-lifecycle-value.ts` | 34 | 34 | 0 | 8 | Mixed | Reads JS value and Date representations. Lifecycle value classification can share admission facts. |
| `@companion.ts` | 31 | 31 | 4 | 0 | Bridge | Installs companion callbacks and task bridges with JS receivers. |
| `agent/loop/turn/cancellation.ts` | 29 | 29 | 1 | 0 | Host | Races the stream's next promise with cancellation and exposes the JS abort error. |
| `@run-engine-observer.ts` | 29 | 29 | 2 | 0 | Host | Awaits user observers and manages consumption and settlement timeouts. |
| `@run-worker-observation.ts` | 28 | 28 | 6 | 1 | Mixed | Creates a worker AbortController and observer queue. Queue bounds should come from Rust. |
| `composition/embedding/vector-projection.ts` | 27 | 27 | 2 | 2 | Wire | Captures vector and request order from JS embedding responses. |
| `agent/tool/rust-tool.ts` | 27 | 27 | 2 | 0 | Bridge | Encodes and decodes tool policy packets and invokes callback bindings. |
| `@run-engine-history-packet.ts` | 27 | 27 | 5 | 0 | Mixed | Decodes publications and identifies supported journal adapters. Marker handling can be derived from the publication schema. |
| `@run-active-timer.ts` | 27 | 27 | 0 | 0 | Host | Owns an active timer reference and clears it on cancellation or settlement. |
| `@agent-policy.ts` | 27 | 27 | 3 | 1 | Bridge | Forwards synchronous and asynchronous agent policy calls to the selected runtime. |
| `agent/history/journal-indexes.ts` | 26 | 26 | 5 | 0 | Bridge | Associates caller journals with hooks and forwards indexed reads, invalidation and clone operations. |
| `@run-skill-discovery.ts` | 26 | 26 | 3 | 0 | Host | Calls skill discovery functions and retains their live results. |
| `@platform-effects.ts` | 26 | 26 | 2 | 0 | Host | Reads platform clocks and entropy that differ across Node and browser environments. |
| `agent/define/definition.ts` | 25 | 25 | 4 | 0 | Host | Constructs and clones public definitions while retaining caller method and object identities. |
| `@run-team-delivery-config.ts` | 25 | 25 | 4 | 2 | Mixed | Reads live team option properties and checks JS prototypes. Rust rules supply field validation. Plain-object recognition and delivery field grouping remain. |
| `@run-memory-handle.ts` | 25 | 25 | 4 | 1 | Host | Shares memory handle implementations by wrapper identity. |
| `agent/team/rust-model-tools-host.ts` | 24 | 24 | 9 | 2 | Bridge | Provides rendering and model parsing hooks for team tools and forwards Rust tool facts. |
| `@run-turn-snapshot.ts` | 24 | 24 | 2 | 0 | Host | Captures snapshot hooks that must keep their receiver and caller functions. |
| `@run-program-contexts.ts` | 23 | 23 | 4 | 5 | Host | Resolves program context providers with caller-owned objects. |
| `@executor.ts` | 22 | 22 | 4 | 0 | Bridge | Creates deferred JS promises for Rust task completion. |
| `@async-iterator.ts` | 22 | 22 | 4 | 0 | Bridge | Invokes the host operation associated with an asynchronous iterator. |
| `agent/team/rust-surface.ts` | 21 | 21 | 2 | 0 | Bridge | Associates JS team wrappers with their owners and forwards policy calls. |
| `agent/accounting/error.ts` | 21 | 21 | 4 | 0 | Host | Provides public AgentRunError prototype and JS exception identity. |
| `primitives/freeze.ts` | 20 | 20 | 0 | 1 | Host | Freezes actual JS objects and walks the reference graph with cycle protection. |
| `composition/provider/activation-host.ts` | 19 | 19 | 6 | 0 | Wire | Connects provider activation and close callbacks to lifecycle handles. |
| `agent/tool/output-schema.ts` | 19 | 19 | 3 | 1 | Mixed | Calls user output validators. Capability checks and verdict mapping can share the validator schema. |
| `agent/tool/argument-input.ts` | 19 | 19 | 0 | 0 | Host | Captures built-in JS parsing, array and property operations used during argument materialization. |
| `@leaf.ts` | 19 | 19 | 3 | 1 | Bridge | Resolves leaf bindings and forwards numeric facts. |
| `@integration.ts` | 19 | 19 | 2 | 0 | Bridge | Registers integration hooks including child and error callbacks. |
| `agent/mode/support/marker-text.ts` | 18 | 18 | 2 | 1 | Bridge | Forwards answer marker queries and projects returned text. |
| `agent/history/config.ts` | 18 | 18 | 2 | 0 | Mixed | Invokes platform text encoding. Inline threshold and limit interpretation could use Rust constants. |
| `@node.ts` | 18 | 18 | 5 | 0 | Bridge | Installs the Node package bridge for platform-only functions. |
| `composition/agent/public-message.ts` | 17 | 17 | 1 | 0 | Bridge | Projects public message and content objects for caller use. |
| `@run-abort-scope.ts` | 17 | 17 | 0 | 4 | Host | Connects parent and child AbortSignals and releases the parent listener. |
| `@freeze-packet.ts` | 17 | 17 | 0 | 0 | Host | Freezes objects at parse time through a shared JS reviver. |
| `primitives/utf16.ts` | 16 | 16 | 0 | 0 | Host | Reads and reconstructs UTF-16 code units including isolated surrogates. |
| `agent/tool/generated-control.ts` | 16 | 16 | 0 | 0 | Host | Tracks control object provenance by identity without adding visible user properties. |
| `agent/loop/turn/model-read-host.ts` | 16 | 16 | 0 | 0 | Host | Settles pending provider reads and propagates asynchronous rejection. |
| `@registry-defaults.ts` | 16 | 16 | 2 | 0 | Mixed | Captures registry defaults through observable JS property access. Defaults can join the configuration schema. |
| `agent/tool/execution.ts` | 15 | 15 | 4 | 0 | Host | Exposes callable execution backends and interceptor closures. |
| `agent/team/composed.ts` | 15 | 15 | 1 | 0 | Host | Constructs the public composed team wrapper around its live definition. |
| `agent/memory/token-estimator-host.ts` | 14 | 14 | 2 | 0 | Host | Reads JS string lengths from caller text for the token estimator. |
| `@mcp.ts` | 14 | 14 | 3 | 0 | Bridge | Registers MCP server callbacks on the shared host. |
| `@history-images.ts` | 14 | 14 | 3 | 1 | Host | Visits JS image content and freezes the returned objects. |
| `@history-freeze.ts` | 14 | 14 | 0 | 0 | Host | Freezes cloned JS object graphs while preserving references. |
| `@callback.ts` | 14 | 14 | 3 | 0 | Bridge | Invokes an externally held callback with the requested receiver. |
| `composition/delivery/ack.ts` | 13 | 13 | 4 | 0 | Bridge | Exposes the delivery acknowledgement exception and validation hooks. |
| `agent/team/team-coordination.ts` | 13 | 13 | 4 | 0 | Bridge | Provides the public team coordination wrapper and binding methods. |
| `@run-catalog-capabilities.ts` | 13 | 13 | 3 | 0 | Host | Invokes catalog pin, lookup, schema and execution mode methods on live catalog objects. |
| `agent/team/managed-model-surface.ts` | 11 | 11 | 2 | 0 | Bridge | Constructs the managed model surface over Rust methods. |
| `agent/loop/turn/repetition.ts` | 11 | 11 | 3 | 1 | Bridge | Forwards repetition key and JSON fingerprint requests. |
| `@run-spill-reader.ts` | 11 | 11 | 4 | 0 | Host | Retains a caller spill reader and invokes it for owned outputs. |
| `@encoded-run-history.ts` | 11 | 11 | 1 | 0 | Host | Retains source packets by identity and installs the history transport. |
| `agent/tool/output-schema-facts.ts` | 10 | 10 | 1 | 0 | Mixed | Captures canonical schema JSON. Canonicalization could share a schema descriptor. |
| `agent/team/managed-task-host.ts` | 10 | 10 | 3 | 0 | Bridge | Forwards managed tasks to a JS task host. |
| `@bind-handle-methods.ts` | 10 | 10 | 0 | 0 | Host | Binds extracted JS methods to the correct handle receiver. |
| `@agent-session-observer.ts` | 9 | 9 | 2 | 0 | Host | Settles user observer promises under a host timeout. |
| `platform/unsupported-error.ts` | 8 | 8 | 1 | 0 | Host | Exposes the public unsupported runtime exception with its JS prototype. |
| `agent/tool/callback-binding.ts` | 5 | 5 | 0 | 0 | Host | Captures and invokes tool methods with their original this binding. |
| `agent/accounting/delivery/data-error.ts` | 5 | 5 | 1 | 0 | Host | Exposes the delivery data exception as a JS Error subclass. |
| `@inactive-observation.ts` | 5 | 5 | 1 | 0 | Host | Identifies inactive observer ports using JS object identity. |
| `@agent-hook-stop.ts` | 4 | 4 | 0 | 0 | Host | Provides the JS exception identity used when a lifecycle hook stops execution. |
| `agent/team/managed-config.ts` | 2 | 2 | 0 | 0 | Mixed | Timeout constants need no JS decision and can be generated alongside team defaults. |

## Line audit of the eight largest drivers

Source line numbers include imports and blank lines. The count table above uses code lines only. The middle column identifies what must touch JavaScript today. The last column explicitly calls out decisions still portable to Rust. No whole file or mixed range is claimed as irreducible.

### run-engine-session.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–130 | Live callback references, weak keys for public session identity and TypeScript declarations | Active, sealed, shared and detached state can be modeled as Rust phases |
| 131–159 | Construct the binding and attach live journal and memory handles, return an observation thunk synchronously | Missing-port diagnostics |
| 160–231 | Read instructions, broker and tool getters, access the JS registry and bind skill functions | Mode and maintenance selection, filtering generated skill tools, missing slot validation |
| 232–307 | Retain callbacks, observe exposed memory and history identity, install the captured capabilities | Shared versus restored snapshot and initial system selection |
| 308–381 | Detect prototype overrides, inspect live registry and history, bind team methods and preserve synchronous errors | Eligibility, restoration, duplicate session checks and busy errors |
| 382–460 | Promise rejection timing, abort scopes, registry callbacks and observer invocation | Compaction admission, active state and event routing |
| 461–525 | Return the async iterator immediately, establish its signals, weak lifecycle tracking and entropy | Opening observation and choosing the existing trace |
| 526–688 | User-provided tool sources, model config getters, hooks, observation and tool references | Request overlays, lifecycle packet, limits, input policy and schema merging |
| 689–747 | Await host effects, preserve error identity, release callbacks and controllers | Terminal classification and lifecycle cleanup order |
| 748–834 | Return the same history and memory objects, freeze public snapshots and invoke activation sources | Queued history sequence and snapshot projection |
| 835–end | Abort a live controller, unsubscribe, preserve close-promise identity and free WASM objects | Reset, sealing, detach ordering and terminal lifetime |

### run-engine-effects.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–117 | Types, observation handles, clocks, JS arguments, callbacks, opaque throws and live timers | Slot bookkeeping and retention |
| 118–204 | Timer retirement, policy callback binding, mutable argument references and abort listeners | Prior argument chain and replacement lifetime |
| 205–341 | Invoke execute, timers, interceptors and detached continuations | Timeout routing and cleanup |
| 342–381 | Await in-flight promises in the required order, retain user metadata by identity | Fault cancellation and settlement order |
| 382–515 | Model, checkpoint, store, hook and user-input calls with original receivers and thrown values | Checkpoint admission, timer outcomes and error classification |
| 516–735 | Synchronous callback returns must stay synchronous, including tool argument and permission hooks | Tool policy cleanup, deadlines, retention and registration shaping |
| 736–830 | Host cancellation, callback batches, active promises and provider receipts | Hook outcome precedence, visible schema filtering and cleanup order |
| 831–end | Race JS timers against the pending tool promises | Teardown outcome handling |

### run-managed-team.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–88 | Registry, timeout validation barriers, construction and event callback references | Eligibility and sequencing of depth and spawn checks |
| 89–151 | Invoke observers, construct lead and optional worker, compare overridden methods, retain team capabilities | Registration and receiver reuse |
| 152–249 | Wake lead, invoke factory, attach cancellation, keep in-flight setup promises | Reuse of prepared workers, setup routing and local registration |
| 250–373 | Intercept waits, acquire signal listeners and invoke board and synthesis effects | Control timing, lookup and callback availability decisions |
| 374–474 | Caller mail, overriding sendMessage, markPending and delivery callbacks | Pending holds and local admission order |
| 475–560 | Abort, close, deliver end hooks and share a close promise among callers | Cancellation sequence, terminal actions and cleanup |
| 561–674 | Return frozen results, notify subscribers and preserve prototype replacements | Snapshot projection, routing, wait and cancellation checks |
| 675–751 | Expose the public actions, subscriptions and promises | Idle, retention and progress policy |
| 752–end | Subscribe to deadlines, signals and completion promises, bind a public receiver | Wait arbitration and command validation |

### run-turn-port.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–112 | Type declarations, JS prototype and descriptor identity, synchronous admission throws | Guard and unknown-key policy |
| 113–202 | Callback captures, history, tool catalog, logger and source activation | System, capture flags, timing, sizing and catalog projection |
| 203–273 | Capture ledger errors, release input, stop iteration and await teardown | Termination and lifecycle end choice |
| 274–355 | Inline call, iterator construction, error rethrow by identity | Result and public error shaping |
| 356–end | Consumer backpressure, iterator return, event delivery and cancellation | Exit routing and drain timing |

### run-team-sessions.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–86 | Published command and receipt types and resolver references | Redundant host member sets |
| 87–165 | Dispatch one batch, resolve sleepers, register workers and invoke cancellation | Batch and redirect validation |
| 166–274 | Schedule a microtask, bind event handles, timers, signals and per-member promises | Enqueue guards, wait ownership and resume routing |
| 275–end | Materialize member handles, submit setup batches and release the engine | Admission checks, publication order and disposal guards |

### run-engine-model.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–59 | Clock and model-call types, live iterator and controller types | Timeout normalization |
| 60–143 | Retain observation context, invoke usage callbacks, pull stream chunks, read clocks and errors | Timing fallback, failure and report shaping |
| 144–190 | Invoke registered adapter or transport, bind actual signals and iterators | Registry metadata fallback and timing setup |
| 191–302 | Report callbacks, cancel pending reads, preserve error and signal identity | Interruption and accounting decisions |
| 303–end | Iterator return and timeout race | Timeout mapping |

### run-engine-compaction.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–80 | Type declarations and capability signatures | Packet types could share a generated schema |
| 81–160 | Observe accessors, provider metadata, user hooks and abort scopes | Provider defaults, request construction and manual trigger policy |
| 161–247 | Stream provider chunks, read reports, call estimators and await iterator cleanup | Byte and overflow limits, summary recovery and teardown |
| 248–end | Read observer properties, clock, logger and error identity | Correlation and terminal classification |

### run-linked-team-effects.ts

| Lines | Host requirement | Remaining portable work |
|---|---|---|
| 1–54 | Transport references, signals and receipt types | Peer lifetime bookkeeping |
| 55–114 | Bind methods, attach a live session, check identity, reject pending promises | Retirement and binding errors |
| 115–177 | Observe abort sources, keep dispatch promises, start timers | Ordered versus concurrent dispatch |
| 178–231 | Inject or send, preserve thrown values and publish callbacks | Completion and notification policy |
| 232–267 | Await idle, runPending and cancellation | Wake eligibility and event choice |
| 268–end | Cancel controllers, detach listeners, return active-session state and await timers | Disposal ordering and idle aggregation |
