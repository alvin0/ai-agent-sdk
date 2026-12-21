# ABI 172 handwritten core inventory

The share script counts 11,708 source lines in 145 files under `packages/core/src/`. Here `@` abbreviates `internal/rust-host/`. Counts include imports and type declarations inside handwritten modules. The categories assign each entire file once by responsibility. They do not establish a lower bound on how many lines must remain handwritten.

- **Mixed** (8,190) includes SDK rules, protocol projections or constants that still need migration. In particular the four largest files need typed state transitions and receipts for sessions, effect settlement and worker lifetime.
- **Host** (2,279) needs JS execution for live objects, platform behavior or callbacks. Some of this code may eventually share generated executors.
- **Bridge** (499) forwards between JS and the selected runtime. Repeated bridge shapes are candidates for facade generation.
- **Wire** (740) is counted here and belongs to the parallel worker. These files are unchanged by this batch.

| File | Lines | Area | Host requirement and remaining work |
|---|---:|---|---|
| `@run-engine-session.ts` | 904 | Mixed | Owns session identity, adapters, caller journals, observers and cancellation. Route eligibility, inherited tool selection, compaction options and close transitions still include SDK choices. |
| `@run-engine-effects.ts` | 888 | Mixed | Binds issued effects to live functions, timers, errors and promises. Tool settlement, deadline ordering and receipt construction still have hand-coded branches. |
| `@run-managed-team.ts` | 815 | Mixed | Holds lead and factory capabilities and pending waits. Eligibility, reuse, initialization and control sequencing remain partly in the host. |
| `@run-team-sessions.ts` | 399 | Mixed | Keeps concrete worker sessions and their pending operations reachable. Session selection and cleanup sequencing can move to typed commands. |
| `@run-engine-model.ts` | 331 | Mixed | Reads asynchronous provider iterators and cancels outstanding reads. Batch thresholds, output checks and teardown rules are SDK choices. |
| `@run-turn-port.ts` | 323 | Mixed | Opens published turn handles and captures the caller's tool and adapter objects. Unsupported option checks and lookup strategy can be specified separately. |
| `@run-linked-team-effects.ts` | 320 | Mixed | Links worker promises to the host wait, abort listeners and receiver callbacks. Timeout decisions and failure classification can move into Rust. |
| `@run-engine-compaction.ts` | 294 | Mixed | Invokes user summarization and persistence during compaction. Preparation and recovery still share control flow with host effects. |
| `@run-tool-policy.ts` | 227 | Mixed | Invokes permission and policy callbacks with their original receivers. Decision normalization and failure mapping could become typed receipts. |
| `composition/embedding/call-driver.ts` | 221 | Wire | Calls embedding adapters and manages abortable batches. The embedding worker owns batch and retry behavior. |
| `@run-program-port.ts` | 211 | Mixed | Exposes nested program callbacks as closures over the current turn. Routing and grant data could be returned with the turn. |
| `@run-worker-setup.ts` | 202 | Mixed | Constructs user factory inputs and retains created sessions. Hook inheritance, guard defaults and specialty merging need a worker configuration plan. |
| `@run-program-host.ts` | 196 | Mixed | Binds live nested tool and agent capabilities to a program generation. Generation validity and grant checks could use Rust tokens. |
| `@run-lifecycle-wave.ts` | 181 | Mixed | Calls lifecycle matchers and handlers, retaining promise and exception identity. Projection, match and failure rules can use richer lifecycle descriptors. |
| `@run-observation-effects.ts` | 174 | Mixed | Starts observers, retains callback receipts and exposes correlation objects. Receipt normalization is a candidate for generated projections. |
| `@run-tool-around.ts` | 172 | Mixed | Provides a callable continuation for user interceptors. Reentry semantics and result classification need explicit receipts. |
| `@run-engine-stream.ts` | 161 | Host | Connects the Rust event queue to asynchronous JS readers, pending batch wakeups, iterator return and cancellation. |
| `@run-lead-synthesis.ts` | 154 | Mixed | Calls the lead model using live session and stream handles. Synthesis request shaping and recovery still need a Rust plan. |
| `@history-batch.ts` | 153 | Mixed | Reads own descriptors, prototypes and JS string and number representations for history replay. Message shape and replay eligibility checks can be specified. |
| `@run-memory-store-effect.ts` | 145 | Mixed | Invokes arbitrary memory store implementations. Snapshot validation and committed version interpretation are still implemented here. |
| `@run-engine-tools.ts` | 143 | Mixed | Calls actual tool methods and renders errors. Concurrency and preparation decisions should be represented by execution plans. |
| `@drive-managed-member.ts` | 143 | Host | Drives the member handle across promise completion, event delivery and release of retained worker references. |
| `@run-model-cursor.ts` | 121 | Host | Owns the live provider cursor and in-flight next and return promises, including interruption of pending reads. |
| `@drive-run-turn.ts` | 117 | Mixed | Delivers events and result objects to JS callers. Terminal verification and publication routing can be derived from the response protocol. |
| `embedding/result-transport.ts` | 109 | Wire | Reads JS vector values and width information. Embedding result validation belongs to the wire worker. |
| `@drive-run-session.ts` | 109 | Host | Feeds commands and pending replies to the owned session and attaches live observation handles. |
| `agent/tool/single-dispatch.ts` | 108 | Mixed | Keeps prepared callable references and timeout signals for single invocations. Capture and outcome projections could share the tool descriptors. |
| `@run-team-member-effects.ts` | 97 | Host | Attaches per-member capabilities, dispatches worker effects and releases host references. |
| `@tool-admission.ts` | 93 | Mixed | Reads own tool fields and methods in observable order. Flag, field and schema limit checks could come from one ingress schema. |
| `@registry-route-store.ts` | 91 | Mixed | Retains adapter objects in a named registry. Key encoding and route update rules could share a registry descriptor. |
| `@local-observation.ts` | 91 | Host | Associates observer identities with local diagnostic queues and callback ports using weak references. |
| `agent/tool/preparation-effects.ts` | 90 | Mixed | Stores preparation callbacks by identity. Error classification and detail construction can use the same schema as invocation failures. |
| `@run-usage-estimator.ts` | 90 | Mixed | Calls user estimators and owns asynchronous deadlines. Usage counter validation remains a separate projection. |
| `@run-event-iterator.ts` | 89 | Host | Implements the event iterator and pending next, return and rejection behavior for JS consumers. |
| `@history-host.ts` | 87 | Mixed | Creates JS history journal handles and callback hooks. Limit projection and commit facts can share admission descriptors. |
| `@initial-history.ts` | 81 | Mixed | Captures initial history once by object identity. Admission and reuse rules could be driven by a Rust receipt. |
| `@grant-admission.ts` | 80 | Mixed | Reads grant descriptors and callable references. Allowed fields and nested grant normalization can share an ingress schema. |
| `@run-engine-registry.ts` | 79 | Host | Associates user registries and adapter references with the correct host lookup and transport methods. |
| `agent/tool/schema-snapshot.ts` | 78 | Wire | Captures property order and snapshot identity for bounded tool schemas. The wire worker owns this path. |
| `@run-team-progress.ts` | 77 | Host | Connects progress notifications to outstanding team waits and their subscribers. |
| `@run-pipeline-timer.ts` | 77 | Host | Arms and clears host timers and propagates abort to live pipeline operations. |
| `@route-admission.ts` | 75 | Mixed | Reads registry entries and preserves user object references. Route key and state validation can share a typed ingress schema. |
| `@run-team-catalog.ts` | 73 | Mixed | Attaches catalogs to session identity. Team control decoding and catalog projection are SDK data work. |
| `@run-engine-history.ts` | 71 | Host | Links the caller's history object and its methods to an owned journal handle. |
| `@run-lifecycle-admission.ts` | 69 | Mixed | Invokes lifecycle capabilities and delivers the projected payload. Support checks and end effects can share lifecycle descriptors. |
| `@run-tool-deadline.ts` | 67 | Host | Combines caller cancellation with tool-specific timers and releases listeners after settlement. |
| `@run-team-board.ts` | 67 | Mixed | Exposes the board to JS participants. Board receipt shaping can share team command schemas. |
| `@run-hook-timing.ts` | 66 | Mixed | Awaits hooks under a host timer. Timing option validation belongs with admission. |
| `primitives/snapshot.ts` | 64 | Wire | Traverses detached JS graphs and freezes snapshots in the wire worker's plain-value path. |
| `@run-team-control-effects.ts` | 64 | Host | Performs issued team control operations against live JS capabilities and their pending promises. |
| `primitives/json-check.ts` | 63 | Wire | Examines JS value kinds and properties for lossless JSON and clone support in the wire path. |
| `composition/embedding/input-transport.ts` | 61 | Wire | Captures heterogeneous JS embedding input and parts into transport buffers. |
| `@run-model-input.ts` | 56 | Mixed | Constructs live adapter inputs. Program request sizes and limits can share a request descriptor. |
| `@run-context-section.ts` | 56 | Mixed | Calls context providers by registration identity. Section acceptance and state normalization could be encoded in receipts. |
| `composition/embedding/planner-host.ts` | 55 | Wire | Measures JS text and transfers embedding requests to the planner. |
| `@run-engine-memory.ts` | 54 | Host | Exposes linked memory methods while preserving live store references. |
| `@run-turn-input.ts` | 53 | Host | Binds caller input injection and pending question snapshots to the correct active turn. |
| `@run-engine.ts` | 53 | Mixed | Reads invocation options and checks engine support including trace, usage and pruning. These are admission rules that should come from Rust. |
| `@run-model-transport.ts` | 50 | Host | Binds the stream transport to a live adapter and exposes its clock and stream callbacks. |
| `@run-entropy.ts` | 50 | Mixed | Reads platform randomness. Attempt limits and identifier formatting could be compiled from a shared identifier schema. |
| `@run-tool-after.ts` | 48 | Mixed | Invokes review callbacks. Outcome shaping can share tool result descriptors. |
| `internal/rust-runtime/delivery-policy.ts` | 45 | Mixed | Binds the Rust delivery policy table. Offsets, action codes and table length can come from its producer. |
| `@run-program-capabilities.ts` | 45 | Mixed | Reads program tool references. Selector and capability facts could be emitted from the grant schema. |
| `@observation.ts` | 45 | Bridge | Resolves observation bindings and forwards tasks, effects and host timestamps. |
| `agent/trace/trace-index.ts` | 44 | Mixed | Maintains an identity-sensitive trace lookup. Direct ID length and root selection are index policy. |
| `embedding/item-scan.ts` | 43 | Wire | Reads text values from embedding items in the wire worker's empty and oversize scans. |
| `@run-team-delivery-config.ts` | 42 | Mixed | Reads team delivery options. Numeric checks and defaults can join the configuration schema. |
| `@composition.ts` | 42 | Bridge | Binds composition receivers and forwards scalar, task and batch calls. |
| `agent/loop/event-host.ts` | 40 | Host | Resolves waiting JS consumers and retains event object identity until dequeued. |
| `@run-team-setup-batch.ts` | 40 | Host | Coalesces independently settling worker factory promises in a microtask and correlates their resolvers with Rust receipts. |
| `@run-team-receiver.ts` | 40 | Host | Stores receiver attachments and caller options by team identity. |
| `@run-effect-driver.ts` | 40 | Host | Collects ordered results from synchronous or asynchronous JS effects and races pending replies against abort. |
| `@run-user-input-effect.ts` | 39 | Host | Calls the user input handler with its live signal and forwards the settled response. |
| `@run-history-handle.ts` | 39 | Host | Links history wrappers and caller snapshot implementations using object identity. |
| `@run-program-question.ts` | 38 | Host | Exposes the nested program question capability and settles its pending input request. |
| `@run-turn-accounting.ts` | 37 | Mixed | Projects turn accounting into public values. Field and error projections could use a receipt schema. |
| `@run-work-clock.ts` | 36 | Mixed | Reads the host clock. Work limit selection and conversion can be Rust-owned. |
| `@run-ready-mailbox.ts` | 36 | Host | Wakes JS promise waiters when a member becomes ready. |
| `stream/abort-race.ts` | 35 | Host | Races JS promises against AbortSignal and removes listeners when settled. |
| `composition/delivery/event.ts` | 35 | Mixed | Associates immutable delivery objects with prepared byte counts. Reuse checks could come from a delivery schema. |
| `agent/tool/errors.ts` | 35 | Mixed | Constructs the public ToolError prototype and calls renderers. Codes and disposition can be generated. |
| `@run-session-call-config.ts` | 35 | Mixed | Reads session call overrides and property presence. Resolution and precedence can join the option schema. |
| `@policy.ts` | 35 | Bridge | Calls synchronous policy exports and host effects with the active runtime. |
| `@run-lifecycle-value.ts` | 34 | Mixed | Reads JS value and Date representations. Lifecycle value classification can share admission facts. |
| `@companion.ts` | 31 | Bridge | Installs companion callbacks and task bridges with JS receivers. |
| `agent/loop/turn/cancellation.ts` | 29 | Host | Races the stream's next promise with cancellation and exposes the JS abort error. |
| `@run-engine-observer.ts` | 29 | Host | Awaits user observers and manages consumption and settlement timeouts. |
| `@run-worker-observation.ts` | 28 | Mixed | Creates a worker AbortController and observer queue. Queue bounds should come from Rust. |
| `composition/embedding/vector-projection.ts` | 27 | Wire | Captures vector and request order from JS embedding responses. |
| `agent/tool/rust-tool.ts` | 27 | Bridge | Encodes and decodes tool policy packets and invokes callback bindings. |
| `@run-engine-history-packet.ts` | 27 | Mixed | Decodes publications and identifies supported journal adapters. Marker handling can be derived from the publication schema. |
| `@run-active-timer.ts` | 27 | Host | Owns an active timer reference and clears it on cancellation or settlement. |
| `@agent-policy.ts` | 27 | Bridge | Forwards synchronous and asynchronous agent policy calls to the selected runtime. |
| `agent/history/journal-indexes.ts` | 26 | Bridge | Associates caller journals with hooks and forwards indexed reads, invalidation and clone operations. |
| `@run-skill-discovery.ts` | 26 | Host | Calls skill discovery functions and retains their live results. |
| `@platform-effects.ts` | 26 | Host | Reads platform clocks and entropy that differ across Node and browser environments. |
| `agent/define/definition.ts` | 25 | Host | Constructs and clones public definitions while retaining caller method and object identities. |
| `@run-memory-handle.ts` | 25 | Host | Shares memory handle implementations by wrapper identity. |
| `agent/team/rust-model-tools-host.ts` | 24 | Bridge | Provides rendering and model parsing hooks for team tools and forwards Rust tool facts. |
| `@run-turn-snapshot.ts` | 24 | Host | Captures snapshot hooks that must keep their receiver and caller functions. |
| `@run-program-contexts.ts` | 23 | Host | Resolves program context providers with caller-owned objects. |
| `@executor.ts` | 22 | Bridge | Creates deferred JS promises for Rust task completion. |
| `@async-iterator.ts` | 22 | Bridge | Invokes the host operation associated with an asynchronous iterator. |
| `agent/team/rust-surface.ts` | 21 | Bridge | Associates JS team wrappers with their owners and forwards policy calls. |
| `agent/accounting/error.ts` | 21 | Host | Provides public AgentRunError prototype and JS exception identity. |
| `primitives/freeze.ts` | 20 | Host | Freezes actual JS objects and walks the reference graph with cycle protection. |
| `composition/provider/activation-host.ts` | 19 | Wire | Connects provider activation and close callbacks to lifecycle handles. |
| `agent/tool/output-schema.ts` | 19 | Mixed | Calls user output validators. Capability checks and verdict mapping can share the validator schema. |
| `agent/tool/argument-input.ts` | 19 | Host | Captures built-in JS parsing, array and property operations used during argument materialization. |
| `@leaf.ts` | 19 | Bridge | Resolves leaf bindings and forwards numeric facts. |
| `@integration.ts` | 19 | Bridge | Registers integration hooks including child and error callbacks. |
| `agent/mode/support/marker-text.ts` | 18 | Bridge | Forwards answer marker queries and projects returned text. |
| `agent/history/config.ts` | 18 | Mixed | Invokes platform text encoding. Inline threshold and limit interpretation could use Rust constants. |
| `@node.ts` | 18 | Bridge | Installs the Node package bridge for platform-only functions. |
| `composition/agent/public-message.ts` | 17 | Bridge | Projects public message and content objects for caller use. |
| `@run-abort-scope.ts` | 17 | Host | Connects parent and child AbortSignals and releases the parent listener. |
| `@freeze-packet.ts` | 17 | Host | Freezes objects at parse time through a shared JS reviver. |
| `primitives/utf16.ts` | 16 | Host | Reads and reconstructs UTF-16 code units including isolated surrogates. |
| `agent/tool/generated-control.ts` | 16 | Host | Tracks control object provenance by identity without adding visible user properties. |
| `agent/loop/turn/model-read-host.ts` | 16 | Host | Settles pending provider reads and propagates asynchronous rejection. |
| `@registry-defaults.ts` | 16 | Mixed | Captures registry defaults through observable JS property access. Defaults can join the configuration schema. |
| `agent/tool/execution.ts` | 15 | Host | Exposes callable execution backends and interceptor closures. |
| `agent/team/composed.ts` | 15 | Host | Constructs the public composed team wrapper around its live definition. |
| `agent/memory/token-estimator-host.ts` | 14 | Host | Reads JS string lengths from caller text for the token estimator. |
| `@mcp.ts` | 14 | Bridge | Registers MCP server callbacks on the shared host. |
| `@history-images.ts` | 14 | Host | Visits JS image content and freezes the returned objects. |
| `@history-freeze.ts` | 14 | Host | Freezes cloned JS object graphs while preserving references. |
| `@callback.ts` | 14 | Bridge | Invokes an externally held callback with the requested receiver. |
| `composition/delivery/ack.ts` | 13 | Bridge | Exposes the delivery acknowledgement exception and validation hooks. |
| `agent/team/team-coordination.ts` | 13 | Bridge | Provides the public team coordination wrapper and binding methods. |
| `@run-catalog-capabilities.ts` | 13 | Host | Invokes catalog pin, lookup, schema and execution mode methods on live catalog objects. |
| `agent/team/managed-model-surface.ts` | 11 | Bridge | Constructs the managed model surface over Rust methods. |
| `agent/loop/turn/repetition.ts` | 11 | Bridge | Forwards repetition key and JSON fingerprint requests. |
| `@run-spill-reader.ts` | 11 | Host | Retains a caller spill reader and invokes it for owned outputs. |
| `@encoded-run-history.ts` | 11 | Host | Retains source packets by identity and installs the history transport. |
| `agent/tool/output-schema-facts.ts` | 10 | Mixed | Captures canonical schema JSON. Canonicalization could share a schema descriptor. |
| `agent/team/managed-task-host.ts` | 10 | Bridge | Forwards managed tasks to a JS task host. |
| `@bind-handle-methods.ts` | 10 | Host | Binds extracted JS methods to the correct handle receiver. |
| `@agent-session-observer.ts` | 9 | Host | Settles user observer promises under a host timeout. |
| `platform/unsupported-error.ts` | 8 | Host | Exposes the public unsupported runtime exception with its JS prototype. |
| `agent/tool/callback-binding.ts` | 5 | Host | Captures and invokes tool methods with their original this binding. |
| `agent/accounting/delivery/data-error.ts` | 5 | Host | Exposes the delivery data exception as a JS Error subclass. |
| `@inactive-observation.ts` | 5 | Host | Identifies inactive observer ports using JS object identity. |
| `@agent-hook-stop.ts` | 4 | Host | Provides the JS exception identity used when a lifecycle hook stops execution. |
| `agent/team/managed-config.ts` | 2 | Mixed | Timeout constants need no JS decision and can be generated alongside team defaults. |
