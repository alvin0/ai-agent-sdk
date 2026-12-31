# Sans-IO run engine

The current session runs the turn lifecycle through Rust code that owns JavaScript values, callbacks, and promise adapters. The slice 2 native agent-3x4 trace counted 94,987 property, call, and construction operations and 2,436 binding entries. The replacement engine is a Rust module independent of the Js trait, Node, WASM, and the clock. Native and WASM expose the same stateful handle.

## Step protocol

A run starts with a checked configuration. A session retains its committed history across runs, and a run retains its current model round, pending operation IDs, tool order, token usage, and public outcome. Start and resume each return one flat step with an ordered batch of public events, a batch of effects, and an optional terminal outcome. Resume accepts a batch of matching typed completions. The engine checks the entire batch before committing any state transition. Missing, duplicate, extra, stale, and wrong-kind completions have distinct protocol errors.

The initial transport is one JSON request string and one JSON step string per invocation. The carrier performs the conversion once. Public objects are constructed from the returned batch. JavaScript keeps the adapter, tool and hook functions, abort controllers, and the pending handle for outstanding I/O. Native and WASM share the step schema.

| Effect | Completion | Ordering |
| --- | --- | --- |
| Open or pull model stream | Ordered provider chunks, EOF, or host failure | The next model call starts after ordered publication from the previous round. A stream pull has one consumer. |
| Parse and execute tool | Tool callback value or host failure | Authorization and admission are in model order. Independent bodies may overlap up to the configured limit. Results publish in model order. |
| Invoke hook or permission callback | Typed decision, replacement args, or host failure | Follow the existing before/after order. An exclusive tool drains an earlier parallel segment. |
| Checkpoint, persistence, or context provider | Host value or host failure | The engine records the intent before calling out and accepts the result only for that operation. |
| Read clock or randomness | Numeric clock sample or generated identifier | Request only when constructing a public timestamp, checking a deadline, or allocating an ID. |
| Sleep or arm cancellation | Expiration, cancellation, or settlement | A timeout stops admission. Already-started operations follow the existing teardown rules. |
| Observer delivery | Delivery receipt or host failure | One ordered batch per step. Required delivery gates terminal publication. Disabled delivery creates no effect. |

The driver iterates over effects, resolves real host I/O, and calls resume once per step. It does not choose the next transition. Stream events remain demand-driven. A pull can publish a bounded batch and pause before scheduling more work when downstream demand is exhausted.

## Feature migration

| Existing area | Destination |
| --- | --- |
| Basic model and tool turns | Rust owns round assembly, message order, step counters, usage, and tool admission. The first integration uses the existing offline agent-3x4 public-API workload. |
| Hooks, permissions, and cancellation | Typed hook effects preserve argument replacement, approval order, exclusive sections, and original errors. |
| Retry and finish rules | Rust owns retry eligibility, retry counters, usage-limit checks, and the decision to finalize. |
| History and compaction | Session-owned history and visibility index. Compaction runs as a separate model effect followed by an atomic visibility update. |
| Observation and accounting | Rust-owned sequence, span, ledger, and delivery state. Observers receive event batches through a host effect. |
| Runtime memory and skills | Rust owns activation, limits, and update policy. Provider and storage operations are external effects. |
| Session lifecycle | One session handle owns committed history and run exclusivity. Public streaming and run promises are driver views of that handle. |
| Team coordination | Team-owned roster, wake watermarks, deadlines, and a set of child runs. External transport uses the same effect protocol. |

Abort is an explicit state transition and cancels the active host effects with their signals. The engine stops issuing new work on abort. It keeps the original reason and waits for the required cleanup effects within the teardown limit. Opaque host errors travel as run-scoped IDs when identity matters. Rust carries the stable code and diagnostic fields and directs the driver to throw the original value or construct the public SDK error at egress. Duplicate completions and results from an aborted epoch cannot change history.

The first implementation remains behind an internal opt-in while the old engine supplies features that have yet to migrate. Output parity and the boundary count are measured before widening the switch. Feature parity on both backends gates deletion of the previous engine.

## First integration boundary

The first opt-in replaces the definition’s turn producer inside the existing public session lifecycle. The engine emits model and pull effects plus ordered tool work. The TypeScript driver executes adapter and tool callbacks, forwards the engine’s history writes to the existing journal in a batch, and forwards the engine’s events through the existing public event publisher. The carrier also accepts explicit abort. This boundary lets the original benchmark enter through the same public session calls while measuring engine entries separately from session, registry, and ledger overhead. The switch remains off by default during this comparison.

The session and model registry shells both still have their original data paths in this integration. Removing their crossings requires typed session admission, an adapter capability snapshot for a registered route, and Rust-owned model-call accounting. A capability snapshot needs to retain the registration generation through dispatch and keep middleware, dynamic model resolution, and observer calls as explicit effects. This allows the public model registry and run engine to share provider selection without invoking the old model-stream driver from each engine effect.

## Ordering and compatibility checks

- Session entry points share admission. `run` and `stream` append a new input once. `runPending` and `streamPending` check the pending generation without appending a duplicate. Injection receives a stable history sequence and is drained at the same model and tool boundaries as today. Reset and close must reject or settle an admitted run under the existing lifecycle rules. A snapshot includes only committed history, memory, and skill activation state.
- A model launch carries the same request descriptor as the registry produces today. Preparation pins the adapter registration and model capability generation through launch. Rust owns retry deadlines and attempt classification. A model stream pulls within its response and event limits, and the engine distinguishes a missing terminal chunk, a provider error, and cancellation.
- Tool argument decoding precedes user parsing. User parsing runs once per accepted call. The engine preserves model order for preconditions, admission, result publication, and postconditions. An exclusive slot cannot overlap the preceding segment. A rewriter invalidates earlier approvals. A completed slot remains in the ledger if another slot aborts or the consumer stops.
- Every suspended action has an effect ID and expected response type. A run epoch ties late completions to their originating run. A tool deadline aborts its capability and waits for the configured teardown window. An uncooperative callback produces the same fatal SDK error with its original cause.
- Public streams close through the same producer lifecycle on iterator return, abort, or observer failure. The event buffer retains its capacity and byte limits. The terminal result and report settle independently of event consumption. Required audit delivery gates publication. Optional delivery preserves its receipt and error fields.
- Team dispatch retains member order and stable membership handles across rounds. A team wraps child operations in its own effect IDs and keeps the wake generation, current round, and active tasks in Rust. Child completion updates the roster before the next decision. Team close cancels started children and drains their teardown effects.

## Owned session and model-call records

The opt-in definition producer measured 24 native and 30 WASM engine entries, with zero Js-trait operations within the engine. The full invocation still made 28,991 native and 33,937 WASM operations. Move basic admission, history ownership, model-call accounting, and terminal egress together. A Rust session handle owns the transcript across runs. It appends only the new input at start, transfers ordered writes from its active run, and exposes snapshots on demand.

The driver resolves a provider capability per model launch. For a registered adapter with default preparation and no registry middleware, call the adapter stream directly. Capture its timing and terminal chunk facts in the completion. The Rust engine derives its model-call record from those facts. Capabilities requiring dynamic preparation, transport-attempt accounting, middleware, or observation can continue through the existing registry adapter during feature integration. Tool and provider effects use the same driver and preserve the actual callback error on rejection. A run assembles its terminal response and usage in Rust before publishing one public object.

## Tool preparation and continuations

The next tool feature group needs two kinds of data at ingress. JSON arguments can be decoded and tracked in Rust. A user parser can return arbitrary objects, so its completion carries an opaque value ID when the parsed result has identity or a custom prototype. The host holds that value until execution and post-hooks finish. Rust determines when the parser, concurrency predicate, authorization stage, user tool, and finalization run.

Interceptors that receive a continuation need a separate effect ID for the continuation. The initial effect starts the user callback. Calling the continuation reports a readiness completion, and the Rust slot issues the next stage. The driver resolves that continuation with the Rust-selected result and reports the interceptor’s eventual completion. This keeps the original call order and allows cancellation to settle the active callback without polling it from Rust.

## Model stream and ordered tool work

A model pull carries one bounded chunk batch. The engine accumulates open blocks in arrival order and keeps the first closed block for each index. Truncation removes host tool calls and projects replay entries with the same retained positions. Interruption keeps the available text and reasoning and prevents dispatch of unexecuted calls. These transitions consume the typed chunk batch already used for accounting.

A tool that needs user parsing or concurrency classification starts with preparation. The preparation completion carries a parsed-value handle and the explicit concurrency classification. Start acknowledges launch and retains the callback promise at the host. The engine can then prepare another slot without waiting for the earlier tool body. Settle awaits the started slots in one batch, then the engine publishes their results in call order. An exclusive slot drains an earlier segment before launch. A tool that fails preparation occupies its original publication slot. An explicit conclusion takes effect after the round publishes all its tool results.

Render and metadata callbacks receive the original parsed value. The host checks that the callback returned lossless JSON before encoding it. The engine renders the default model-facing value and failure block and attaches the structured result to history. The public error class and an opaque error ID are retained when a fatal user error crosses the boundary.

## Turn hook effects

Before-step callbacks suspend model dispatch. The engine gives the callback the current projection and one snapshot of committed history. The completion contains a typed decision with an optional replacement and a prepend list. The request projection can change while the committed transcript remains available to later callbacks. A rejection produces the public step-rejected outcome without opening a model stream.

After-tool-batch callbacks receive the lightweight model-order result summaries once the engine has published every completed slot. A callback receipt allows the engine to make the following model or terminal transition. The run requests these effects only when the callback was present at admission.

An interceptor continuation uses a separate invocation ID for each call to `next`, including concurrent calls by the same interceptor. Rust chooses the next layer and emits its effect. The host retains the promise for each continuation and resolves it only upon receiving a resolution effect. A tool authorization update invalidates earlier approvals and causes the revised arguments to be reviewed before launch.

## Team readiness and member identity

A team assigns stable member and effect IDs. The host may submit the completions available in a wave while other members retain pending operations. The team checks every ID and completion kind before accepting the wave. A member receives its own completed batch in issuance order once every operation in that batch has settled. A slow worker does not delay the next effect of an unrelated ready worker. Worker completion updates the Rust roster before the host receives the public outcome.

Pinned memory belongs to the session alongside its committed transcript. The original objective is captured once. Rust projects the bounded memory text into the adapter request and into any before-step callback context. A callback that replaces the request message list controls whether that projection remains in the request. The stored history keeps the original messages. Provider parity checks compare request text, source tags, and block order after dropping generated message IDs.

## Public stream delivery

The stream handle starts the run eagerly and exposes independent promises for its result and report. Rust keeps bounded batches of encoded events. The consumer drains a batch as one binding call and yields its public objects locally. The producer can continue while a consumer has unread events, subject to the existing count and byte limits. Overflow cancels the run with the existing event-buffer error. An iterator that has begun consuming can cancel and await teardown when it closes.

A model iterator can pause after producing its first chunk. The host returns a batch once available chunks are drained and holds at most one outstanding read per iterator. Returning a stream iterator stops the public queue and cancels the run. The driver observes an abort while an effect is pending and leaves late completions outside the run. Rust preserves the portion of the assistant message it already received and marks the history event interrupted.

Request retries use a separate completion from the before-step decision. Rust tracks attempted requests, work steps, consecutive request failures, and retries granted. An error hook receives committed history. If it grants a retry, Rust retains the request's accounting evidence and omits its draft assistant message from history. Hook-emitted maintenance events return in the completion batch.

History admission charges the serialized entry, including sequence and surface operation. Rust validates a batch's entry count and bytes before updating the transcript and terminal-input index. A rejected batch leaves the preceding committed prefix available. The public history snapshot comes from that prefix.

## Continuations and authorization

The scheduler reserves a tool slot before asking the host to parse its arguments. Rust holds a capability ID for the parsed value and keeps the authorization phase in the slot. A pre-policy response either allows the call, denies it, or enters an ordered permission review. Each permission callback can veto. Replacing arguments clears previous approvals and runs pre-policy again before an approval applies to the revised value. A broker handles asks without an approved decision from a callback. Rust returns denial delivery as one effect, with callbacks performed in registration order.

A policy invocation can post a continuation request before its own promise settles. The driver forwards ready requests and completions in one batch and leaves the invocation pending. The Rust chain tracks each request until it can resolve that invocation’s continuation. This permits nested and repeated calls to next without using a Rust callback to enter JS or waiting on a promise that needs another Rust transition to finish.

Observer-enabled runs reserve span and event IDs in Rust. The host calls the installed observer on publication batches and returns ordered, typed receipts. Rust checks identity and durability before recording receipt counts or releasing a terminal audit response. Stream-only runs use the same typed spans and public event batches while retaining event delivery independent of result settlement.

## Session checkpoints and public handle settlement

The Rust session validates the fixed tool catalog at session creation and shares it across turns. The public checkpoint publishes the journal and pinned memory together. Initial memory can be imported once if the application edited the public memory object before beginning its first turn. Public memory writes after that go through typed session methods. Reset preserves the previous detached memory view for callers that retained it and starts a new conversation. The driver keeps session admission closed until effect teardown settles.

The iterator and run result have distinct cancellation contracts. Returning the public iterator cancels the run and rejects its result with the finalized report. A signal supplied by the invocation can produce the ordinary aborted outcome. Internal publication envelopes are parsed without a JSON reviver. Immutable adapter and hook values are frozen at callback delivery, and the terminal response is frozen when it becomes public.

## Pending session input

An active model request sees an immutable request projection. Input arriving while a model or tool round is in flight waits in the Rust session queue. The session validates input at admission and charges its proposed entry against committed and queued history. Each admitted item retains its byte charge and arrival order. Public checkpoints may include the waiting inputs while the model-facing transcript still excludes them. At a request boundary, Rust commits the waiting batch before taking the next projection. The next request can be a retry, a continuation requested by a hook, or the final structured answer. A queued task reaches that structured request directly even when there is no completion hook. If a new task or managed-team settlement arrives during the last answer, it can extend the run. An ordinary application notice is retained for later requests.

The opt-in entry point still has compatibility routes while features move. Its eligibility depends on the session capabilities, definition mode, and invocation fields. A session admitted to the old engine must keep its existing transcript and memory when a later invocation checks the switch. If the experimental run has already written state and a later invocation needs a legacy capability, the compatibility route must transfer one checkpoint before executing that invocation. This transfer belongs to the experimental rollout and can be removed once the replacement handles the full contract.

A model route supplied for a specific invocation is part of that run's admission data. Rust stores the admitted provider and model on that run so assistant history and accounting use the same identities as the adapter request. Normal turns inherit the session route. A model call that already started before cancellation retains its partial usage and abort timing. A cancellation before the adapter effect is dispatched creates no logical model call.

Public stream tracing publishes the root span before the turn, a chat span before its step, and a tool span around each tool call and result. Rust allocates span IDs and tracks their parentage within the run. It uses the step's timestamp to publish those events alongside the existing chunk batch. The public request preview is bounded to the last eight messages and uses the same truncation policy as the prior stream. Closing the run settles any live spans before the terminal batch.

## Durable callback boundaries

A checkpoint is a typed admission effect. A model checkpoint sees the prepared request and the committed history. The driver holds that request by effect ID while the callback runs. Rust emits model dispatch only after a matching successful receipt. The driver releases its reference when the adapter opens or the run is cancelled. The stream's Rust state keeps a bounded preview across the checkpoint, so it can publish the chat span at dispatch without publishing another copy of the request.

Tool slots wait for authorization and prior exclusive work before asking the host to checkpoint. The checkpoint receives the tool call and committed history. A failed receipt produces the tool's ordered error result and prevents its tool body from starting. The original capability is retained on success and released on failure or abort.

Managed-team state needs persistent member sessions in addition to a completion router. The router owns readiness and effects by stable member ID. The roster owns addresses, admission, worker status and pending work, and it applies worker settlement before resolving the application receipt. Member sessions retain history and accounting for follow-ups. The lead consumes the same typed settlement stream as worker callbacks, and the public team API projects the roster's state on demand.

A turn-completion hook receives a candidate outcome and the committed transcript after the provider draft has been published. It can yield, append valid application messages, or finish. Rust checks the entire continuation before appending it and permits another request only when work capacity remains and new context was admitted. One or more new messages count as one continuation regardless of their number. An aborted turn exposes a terminal hook with continuation disabled.

## Model admission and restored checkpoints

Provider observations can report an invalid chunk, a terminal-order violation, or a response limit. Rust retains the accepted prefix and the first failure. A failed request that still has a live iterator yields a close effect. Its completion reports teardown and preserves the request's billing evidence. The wire decoder can use the incoming packet's raw JSON slices to count provider bytes. This keeps the byte budget exact without walking or serializing every decoded property again.

An append-only checkpoint can populate the Rust journal, visible transcript, input index, and pinned memory in one admission. Its durable sequence numbers survive restore. The journal counts actual human inputs as it commits rows, which determines the public turn number even when one run consumed several pending inputs. An explicitly supplied custom history retains its existing extension contract until the Rust history port supports it. A replacement checkpoint also needs the typed surface index for its recorded visibility changes.

A team admission packet installs member sessions by typed member ID. Each ready packet contains at most one command for a member and may interleave starts, reply batches, and cancellation for different members. Rust validates the member addresses and reply shape before applying the packet, commits each session independently, and writes its typed publication into the shared result buffer. The host dispatches only the published effects and collects their replies. It can deliver a member's completed response while other members still wait for model or application I/O. A member's next start retains its journal, pending input, memory, and effect sequence. Cancellation still allows that member's terminal cleanup hook to run.

## Tool authorization

A prepared slot keeps a parsed argument capability, the scheduling class, and the Rust authorization state. A user interceptor can suspend on its continuation. Rust addresses each invocation and continuation by ID, and the driver batches replies that are ready. An argument revision installs a new capability only after the user parser accepts it. It clears earlier approvals and re-enters the guard chain with replacement disabled. A denied call publishes its result in the original slot and never reaches checkpoint or execution.

An approval broker requires one additional public notification when it registers a request and an explicit settlement receipt when it answers. Tool body and post-tool interceptors need the same continuation protocol with their own result types. Their compatibility paths remain in use until those receipts and cancellation semantics are implemented.

The public stream iterator consumes a decoded batch in order. Only a read at the end of the available queue waits for a host wakeup. Concurrent iterator requests preserve submission order, including return and throw. Closing a Rust-owned session ends execution but can leave the closed transcript in Rust while public history or memory still references it. Snapshot export or a compatibility handoff materializes that state. A carrier without finalization support exports and frees the closed handle at close.

An exhausted model stream contributes one finish fact to the Rust model report, public chat span, and terminal diagnostic ledger. Provider-facing error details on the public span and sanitized accounting errors come from that fact. The first-output clock starts on model output chunks, following the existing model-call accounting rules.

## History replay boundary

Public projection accepts caller-owned history prefixes and preserves the original message references. The previous batch forwarded the prefix to Rust, called back to capture replay metadata, converted the result indexes to individual JavaScript numbers, and called back again to build the public projection. The replacement passes one typed metadata buffer in and returns one typed index buffer. The calling layer retains the input references and builds the requested message or surface objects from those indexes. The Rust decoder checks operation tags, finite sequence numbers, range bounds, and explicit target-list termination before replay.

## Session effect transport and Edge cancellation

Agent sessions drive the effect loop through one internal session port. The local carrier returns a publication synchronously. A shared team carrier can wait for a group of ready member commands and return publications to the same driver. Publication invalidates history projections and notifies a stream consumer once, after Rust commits the step. Only the effect port invokes the model, tools, and hooks.

The host connects the run, model read, and tool scopes to the corresponding abort signals. Runtimes with `AbortSignal.any` use the native composition. The Edge fallback forwards the original cancellation reason and releases the parent listener at effect or run settlement. The packed fixture exercises a real tool round and checks that the replacement session constructor ran.

Plain-text output format, media projection flags, and explicit tool choice are captured for one invocation and forwarded to the model. Rust retains the typed tool choice for stream span input. An explicit session opt-out of compaction takes precedence over the definition default. The configured and invocation output choices still select the established engine for structured-output runs.

## History transactions and suspended result policies

The next history slice puts durable rows and their visible projection in one Rust journal. Appending a row extends the visibility index and reserves bytes without replaying the prefix. A replacement validates its current target IDs and stages the changed positions before committing rows, limits, and identities together. A checkpoint keeps stable historical sequence numbers across restores. A compaction summary crosses as model-chunk batches. Its receipt must match the current compaction identity and the selected journal generation before Rust can replace the prefix.

A tool result policy sees the checked result from the original slot. Rust runs the after-callback continuation in model order while tool bodies remain eligible to overlap. Rust selects the starting callback and returns a result-review effect. The host invokes the registered callbacks through the same synchronous next() chain the user supplied. Rust receives the outer decision once and projects accept, replace, and block, including the existing rule that an interceptor cannot turn a failed tool into a successful completed call. An application exception crosses as an opaque reference for the final error. No tool body or callback can publish a sibling's result out of order.

The current stream reader can create extra promises while testing whether a read is ready. The measured opt-in run created 258 promises in the result-only workload and 1,032 when the same agent streamed public events. A pending asynchronous iterator read has one owner between batches. The proposed cursor batches reads that have settled, returns available events if the next read is parked, and keeps the parked read for the next pull. Model event ordering and early availability remain part of the verification.

## Retained history views

A session exposes one history facade for its lifetime. A held reference continues to see the journal after additional runs and during a user callback. A public read includes the highest contiguous row already materialized by that facade. Rust returns the missing suffix and, when requested, the ordered visible sequence numbers. The host preserves the identity of already published entries and messages and returns a frozen public array. Snapshot export creates a separate frozen value. A public append passes the full write batch once, commits through the same Rust journal as an engine step, and publishes only the accepted rows. Internal appends and compaction update that journal directly.

## Team member command batches

A shared team carrier admits session configurations by member ID and owns each member's journal, model and tool state, event queue, and pending effects. The command batch contains starts, ready completion batches, or aborts from distinct members. The Rust side validates addresses and receipt shapes before changing state. It serializes member publications into one result packet, using the same publication type as a standalone session. A member failure is associated with its address so it cannot suppress an unrelated member's completed work. The host coalesces commands that arrive in the same microtask and settles each member promptly. It keeps only the pending effect capabilities and the promises returned by the public member APIs. Dependency readiness, settlement, and retained worker addresses stay with the Rust team state and carry stable IDs across close and respawn.

## Run budgets and lifecycle admission

The run keeps charged usage, work steps, dispatched calls, the recent action suffix, and consecutive tool failures as Rust counters. The existing exhaustion precedence selects another work request, a final report with tools disabled, or a terminal reason. A reserved final report is a separate model phase. It preserves the original budget trigger and can still record provider failures and authoritative usage. The host supplies a monotonic sample with the receipt it is already returning. A timer is an effect only when a real wait can exceed a deadline.

A session commits model selection after a successful pre-switch receipt and before the post-switch callbacks. Initial session hooks run once per lifecycle, with startup and restore represented explicitly. A prompt hook may reject or rewrite input before the journal commits it. Closing or resetting captures and ends the existing lifecycle before admitting another. The Rust state tracks which lifecycle has started. The host receives ordered callback requests and runs the callbacks that are registered for each request. Concurrent registrations for one event return one completion batch, which Rust merges in registration order using the event's decision precedence.

## Reusing model input projections

The provider still needs a complete messages array for each request. The current replacement session serializes those messages in full at each model effect. A later publication can name already exported immutable history rows by durable sequence and carry newly exported message bodies once. The calling layer retains public message objects and forwards the requested order to the provider. Journal generations fence visibility changes, and callback-produced messages use request-scoped identities. A dropped or failed publication must never make an unmaterialized row eligible for a later reference.

A team wave decodes all member addresses and receipts before applying any of its commands. An invalid effect ID therefore leaves the entire wave retryable. A session-domain failure during execution is returned against its member address with an explicit error code, so a provider or a history error in one member does not consume another member's state. The publisher shares the ordinary session's borrowed response representation and serializes each member's response directly into one outer packet. The same renderer supplies the stream queue, ordinary response, and member response.

Request span previews keep the existing eight-message limit. The replacement computes them from borrowed Rust messages, without constructing JSON records for each input block or dispatching callbacks for request fields. The formatter stops once it knows that the normalized 600-code-unit preview needs an ellipsis. It must preserve the whitespace normalization, isolated UTF-16 units, and last-message and producer fields in the current public events.

The team payload audit covers each model request, the lead's durable history, each worker result, and the terminal lead response. The idle lead receives one immediate settlement message per completed worker, in settlement order. When the lead is running, the roster retains notices and drains a group of up to eight once the lead is ready. This rule belongs to the Rust coordinator. A completion packet can carry several replies while the coordinator publishes distinct idle-lead notices. Each emitted notice computes the remaining workers after accepting that settlement and before accepting the next one.

A pending stream read reserves one delivery. The next Rust publication can include that event batch directly with the step, and the driver hands the materialized array to the pending reader. When the reader is busy, Rust retains the batch in the same bounded queue. The queue checks limits before either delivery path, and final publication still closes the stream independently of its result. This removes a separate event read after a step when the consumer has already asked for events.

The team coordinator will use the same lead, worker, and attachment prompt renderers as the existing control plane. A worker configuration captures its role and write scope during admission. The model-facing role prefix and tool-access guidance are computed from that retained data. Progressive tool visibility is selected from the roster and prior successful spawns when Rust creates a model request. The model still receives the existing tool schemas and source metadata for delegated work and settlement messages.

Managed worker admission resolves names, validates task and specialty bytes, and normalizes write scopes before creating a member session. Dependencies retain worker IDs even if an address is later removed or reused. The coordinator supplies the resolved request only when a user factory needs it. For an ordinary worker, the session uses the retained definition and the same adapter capability as the lead. Model controls carry typed commands for spawn, wait, message, result reads, close and progress. Their authority and scheduling decisions stay with the team. Host effects cover user worker factories, configured hooks, model streams, tool bodies and actual timer waits.

The public managed-team experiment uses the standard creation, spawn, wait, run and dispose entry points. The Rust coordinator retains the lead session template. A host spawn sends the worker request and a clock sample, and the coordinator allocates the member, opens its journal, resolves dependencies and returns the ready addresses. An effect capability associates a ready address with the actual adapter run. Scope admission compares normalized scopes before committing a worker slot. The lead and worker prompts and catalog schemas use the shared Rust renderers. The team records model requests and terminal usage from the member steps before publishing its public snapshot. Separate receipts identify the member throughout a wait, including when a name is reused.

Closing first marks the relevant Rust members. The host cancels and awaits their active effects. Finishing the close releases slots without publishing those cancelled runs as failed worker notices. Disposing the whole team marks the batch before cancelling effects so a concurrent settlement cannot dispatch another worker during shutdown.

The first public experiment routes host-created local workers and the lead in the basic session mode. It is gated by an internal switch until model-issued controls, external links, lifecycle hooks, and the remaining coordination surfaces have replacement paths and parity tests.

## Team-local model commands

The team coordinator resolves managed tool IDs when it builds a member's catalog. A member runs ordinary tools through the driver and sends managed tool requests to the Rust coordinator. The coordinator validates and commits the preceding journal entries before applying a managed command. A quiet message reserves mailbox capacity, appends to the recipient's journal, then retains the accepted delivery record. A rejected delivery releases its reservation and settles the original tool slot with a failure. The next model instruction sees the committed result in the same tool order as any other call.

A managed command that waits for another member parks the sender by its effect ID. Child readiness and settlement can move other runs forward while the sender is parked. An actual timer or adapter call remains a host effect. A spawn publishes the new member's capability descriptor in the team batch so the driver can invoke its adapter and registered tools. The coordinator owns the identity, roster, instructions, dependency state, transcript, and cancellation state. One batch carries both member publications and newly ready members. Returning a wait receipt requires the original effect ID and epoch, so a simultaneous host abort cannot revive a closed run.

Internal tool transitions can occur between two publications. They retain tool call and result order, and publish the associated span facts with the other events in that step. They check journal limits before a local action can change another member's state. A child feeding quiet context into an active lead follows the same injection barrier as host input. Active runs keep their already-issued provider request, and pending context reaches the next eligible model request.

### Parked waits and timer receipts

A model-issued wait resolves targets to member IDs at admission. The wait graph stores the sender, pending tool effect, ordered targets, and optional monotonic deadline. Reverse edges let a worker settlement find the waits it can advance without scanning other runs. Rust rejects a cycle before adding any edges. A member that still has unresolved targets leaves its tool slot pending and publishes the event prefix before pausing.

A worker completion can publish additional member steps in the same team batch. Rust resumes only the tool effect that issued the wait. A timeout receipt carries the original effect ID and a fresh time sample. An early receipt can request the remaining delay, and a receipt for an expired or cancelled effect has no state effect. The driver keeps a publication callback and registers a real timer or abort listener for a parked member. The wait itself uses Rust state and no JavaScript promise.

Completing a wait claims only the reports returned to that caller. A report already injected into the lead's journal remains available for explicit read and is excluded from subsequent waits. Cancellation releases the wait graph edges without claiming a report. Worker settlement order determines the order of newly returned reports when several replies arrive during a wait.

## Structured-output phases

A structured run with callable tools begins in a process phase. Rust labels its streamed text as commentary and keeps the tool scheduler active. On a clean stop it commits the finalizer instruction and issues a final-phase request without charging another work step. The driver forwards the configured schema for the final request and uses the existing provider shape for registered tools with tool choice set to `none`. A structured run without callable tools starts in the final phase.

Rust validates the final JSON syntax and rejects a host tool call during finalization. Stream spans and checkpoint requests identify the phase that issued each model request. The first implementation covers requests without a custom output validator. To admit a validator, Rust must publish a validation effect with the selected final text and receive one success or failure receipt from the host. The user callback must run before an otherwise valid final reply with a disabled host tool call is rejected.

The output-validation effect carries the assembled final text and a typed receipt ID. When an invocation installs a validator, the host parses the text and invokes that callback once. The receipt reports success or rejection. Rust chooses the resulting error, including the precedence of a disabled tool call over a malformed final result. The run retains the assembled reply while the callback is outstanding. A structured run without a callback checks JSON syntax inside Rust. Model-request billing evidence stays attached to the provider completion.

The default-engine migration uses a forced-backend test gate that rejects legacy session starts, low-level agent or turn execution, and legacy team initialization. Its coverage mode groups fallback admissions by capability flags and option keys. Enabled features should be visible as Rust session or team constructors in the coverage report. A passing legacy-enabled test run remains useful as a compatibility comparison while the strict gate is being brought up.

### Context maintenance admission

Automatic compaction must pause an owned request before its checkpoint and dispatch. Rust owns the current projection generation, per-turn overflow budget, pressure cooldown, and remaining summary attempts. The model metadata effect supplies the original model's context and output reserve plus the summarizer's model limits. The compaction planner then selects from the owned projection using the same accounting as a manual checkpoint.

A summary dispatch and its ordered stream receipts use the existing bounded model reader. The summary commit changes journal events and the model-visible projection as one transaction. The suspended request can then be assembled from the new generation. A context-window failure uses the separate overflow budget and retries only after a successful checkpoint. Failed pressure maintenance applies cooldown and leaves the previous projection available. Cancellation follows the active model's stream teardown rules and keeps the caller's abort reason.

### Tool catalog and approval effects

A session captures its static tool catalog and schemas once. Tool callback capabilities stay with the host driver, indexed by the Rust tool IDs. An externally refreshed catalog needs a request-scoped snapshot so the schemas shown to the model and its later tool calls resolve against the same revision. Catalog refresh is an effect when it invokes a user source or performs I/O.

An approval can publish a pending request before the broker settles. That requires two ordered receipts for the same tool slot. The host invokes the broker, returns its request ID and public request data, and holds the pending operation. Rust publishes the request event and resumes the slot with a wait effect. The host then returns allow, deny, abort, or a callback failure. Rust applies the choice against the argument revision that was approved. Cancellation invalidates the slot and aborts the broker signal, and later receipts for that slot cannot dispatch the tool. This ordering is required for brokers whose request listeners answer synchronously.

### Numeric turn budgets

The TypeScript reference keeps work steps separate from report requests. A run that uses its last allowed work step may still return a natural answer. If another work step would be needed, Rust enters a tools-off report phase. That request retains the prior tool schema list, sets tool choice to none, and adds the existing final-report instructions. An empty report may receive one recovery request while user input remains unanswered. The public outcome retains the exhausted budget, the report-answer flag, and the total number of requests.

The tool limit is charged at dispatch so concurrently running calls cannot exceed the allowance. Spending the exact allowance still permits a regular model request. A denied dispatch carries the existing tool-budget result and stays in model order. The stop policy omits the report request, and the continue policy leaves the dispatch open and publishes the existing budget notices.

### Observation receipts and the terminal checkpoint

An observed run carries its resource, correlation, sequence, and delivery counters in the session handle. Each publication can include an ordered batch of span and capture actions. The host invokes the installed observation port and returns the receipts with the next effect completion. A provider stream receives the run correlation and starting sequence for the duration of that dispatch. Its receipt returns the last used sequence and model delivery counters before the following run publication.

A terminal checkpoint needs its own completion when delivery requires an acknowledgement. Rust retains the outcome and its terminal timestamp while that checkpoint is pending. The receipt determines the delivery boundary and audit status before the final public report is materialized. The unobserved path has no observation batch or checkpoint wait. A custom port that fails to open a span still needs the existing fallback correlation and diagnostic in the report.

Operation starts, ends, and captures carry checked span handles. Rust accepts a receipt only for the pending handle in its original order. An out-of-order carrier receipt leaves the wave pending. A malformed user capture receipt counts as one rejection and records the observer error. Other valid receipts in that wave still update delivery. Reliable and audit modes checkpoint the terminal event. Operational mode captures the same event synchronously.

The host snapshots each callback's return values once and retains only the end callback for each admitted span. Rust validates the correlation and applies fallback identities when the callback throws or returns an invalid span. The provider sequence lease has an identity and a last-used cursor. An abandoned or duplicate receipt cannot move the cursor backward. The report uses the same delivery state for the run and its model-call records.

### Low-level turn entry points

The low-level turn and agent entry points must drive the same Rust run state. They supply an existing public history object, registered tool capabilities, and a model binding. Admission must preserve the identity of that history object while the Rust log processes journal transactions. A low-level turn snapshots its policy and callback registrations at admission. A later turn can select new bounds and model settings against the retained history generation.

The public low-level iterator and direct sink apply backpressure to effects as well as event reads. Their driver must await the current event batch before executing the next step's host work. The ordinary session stream can retain its bounded producer queue. Both surfaces share Rust event and span rendering, with their existing lifecycle markers selected at admission.

An externally supplied history can be shared by callers. Observing its generation must detect any write made through the public history object, including writes from a hook during a run. A commit must preserve optimistic generation checks and return canonical entries to both callers. The session-to-history handoff must be tested with held references, hook mutations, cancellation, and consecutive low-level turns before the old entry points can be removed.

### Usage policy receipts

A registered usage policy is evaluated after the provider report returns and before its tool calls can be dispatched. Rust decides whether to accept the report, warn, require usage, or request an estimate. An estimate is a user callback effect. The driver supplies the model request it already holds and applies the configured deadline to the callback. Rust validates the estimate's counters and uses them only for values missing from the provider report.

A failed requirement retains the provider's evidence and assistant message. Rust records the declined calls in order and publishes a usage-required terminal report without invoking their tools. Cancellation invalidates the estimator receipt. After a valid estimate the accounting still distinguishes estimated counters and authoritative provider counters.

### Program context renderers

A program's optional description callback is a user capability. For requests that may use one, the engine captures the catalog before the step hooks. Rust resolves grant selectors against the captured source generation and prepares an ordered description batch. Each resolved descriptor uses the same name, schema classification, and 256-tool cap as the execution grant. The host invokes the registered renderers and returns one ordered completion. A callback failure retains the previous text, an absent renderer retracts it, and Rust applies replacements to the existing journal rows before the step hook reads them.

The model dispatch still captures its own catalog after user hooks can update tools. The engine uses that generation for model visibility and child execution. A program with no description capability keeps the ordinary single catalog capture. Description requests identify callbacks by tool name. The engine schedules execution through the tool effects.

### Ledger limits

The owned ledger charges each record once as it is admitted. Model-record and attempt counts are checked when the provider report arrives. Tool-operation limits are checked before an admitted body can execute. The serialized-byte counter measures the newly charged record in the same canonical encoding as the public ledger. Report reads never revalidate prior records or change the counters.

A limit failure retains the committed history prefix and publishes the existing ledger-limit code. The failing operation must not reserve a tool slot or add an invalid record. Cancellation still closes admitted operations that have no terminal receipt.

### Deep run state

The run stores the active self-check, candidate self-check for the current tool batch, retained draft answer, and latest steering generation. Rust admits `submit_result` against the complete batch so a substantive sibling or a duplicate submission cannot satisfy the gate. A later substantive tool or human input invalidates an accepted self-check before the next request. A user clarification runs as an effect and returns an answer, dismissal, timeout, or abort receipt.

Rust applies the existing self-check prompt and answer-marker policies to the retained draft. The stream suppresses split marker prefixes and the transcript applies any final replacement to the same assistant row. When a callback can inspect or alter completion, the engine publishes the normalized outcome to it once and resumes with its decision.

### Deadlines

Rust owns each deadline, teardown deadline, and generation. The driver arms and clears real timers and returns a monotonic clock sample with the original generation when a timer fires. The engine ignores stale wakes and re-arms an early wake for the remaining interval. Cancellation sends an abort effect to the active callback and retains the slot until it settles or the teardown deadline expires. A late callback receipt cannot commit the slot after teardown.

The model keeps separate total-call and read-idle deadlines. A worker deadline starts when its run becomes ready. Time spent waiting on dependencies or setting up a worker does not count. Hook and tool deadlines are attached to the actual callback capability.

A managed worker receives a deadline capability only when Rust marks it ready. The start packet carries the configured duration, and the host installs the active-run timer before starting adapter work. A timer receipt identifies the worker and active epoch. The coordinator claims settlement once, retains any partial answer, and uses the existing timeout outcome and notice text. Explicit cancellation and closing keep their own settlement reasons.

For streaming admission, the driver settles the root open and start capture before returning the handle. Rust supplies the resulting trace ID. The subsequent skill, turn, provider, and terminal actions proceed through the regular driver, so a durable terminal checkpoint can still suspend without delaying creation of the stream handle.

### Budget boundary and late input

A natural stop after the last allowed work step keeps its answer. If input arrived after dispatch, the terminal transaction commits that input after the assistant row and leaves it available for the next invocation. A tools-off report still applies when the last allowed step dispatches tools and the run needs an answer to the original request. The continuation flag passed to completion and turn-end hooks uses the same remaining work counter.

A failed model request retains its draft and queued input separately while the retry decision is open. An accepted retry commits the queued input before constructing its next request. A declined retry commits the draft first and then the queued input. This ordering allows the history index to identify an unanswered message and keeps inputs which the model had not received outside its response boundary.

A compaction journal event shares a span owned by the stream publisher, keyed by the compaction ID. The start span precedes the start event. The end event precedes the span receipt and carries the same trace. A successful or failed receipt closes the span once and reports the before and after estimates and any backoff fields. Terminal cancellation closes any active span whose compaction has no receipt.

### Shared journal admission

A standalone history and a session history need the same carrier handle before the low-level turn can borrow history without copying its transcript. The journal retains the surface entries and revision index across turns. The JavaScript history retains its public identity and caches only immutable entries already materialized for a caller. New model or hook receipts apply changes to the retained journal. A second caller sees those commits immediately on its next read.

For history subclasses, public method overrides remain user capabilities. In particular the low-level turn calls an overridden snapshot at the same phases as the existing entry point. The adapter passes the custom snapshot as a single batch when it is requested. A canonical history keeps the journal directly and needs no snapshot effect.

The shared-history cursor tracks the committed row count and the surface generation. An append advances the row count without changing the generation. With an unchanged generation, the next command reconciles just the appended rows. A replacement rebuilds the visible projection. The same typed handle stays attached while the user callback runs. A synchronous Rust command borrows the journal and returns it when the command exits, including the error path. The turn iterator receives the event batch in that command's response and applies public backpressure before sending the next command.

A shared journal commit takes a revision captured before staging the transaction. Revision conflicts leave the previous journal and projection available for the next operation. Direct appends and compaction replacements use the same transaction entry point. Tests already exercise custom snapshot hooks, replacing visible rows, and tool/result pairing in the retained tail. They will run with the low-level legacy route disabled when this handoff is wired.

For a batched provider read, the host clock receipt includes when the last read actually settled. A timer wake can then be early relative to the refreshed idle deadline even though it was correct when armed. Rust checks that the read timestamp belongs to the pending model generation and lies between dispatch and the timer wake, and sends the remaining delay when the stream has made progress. Tracking that timestamp alongside chunks does not call Rust for every chunk. The total-call deadline always has the original dispatch timestamp. Backpressure gaps use the existing read boundary when a new wait begins.

### Aggregate token admission

The token ceiling latches in Rust after each logical model receipt. The ledger charges the selected logical and attempt usage once for that receipt, incorporating the permitted estimate only where provider evidence is missing. It checks the latched stop before a tool batch, retry, structured finalizer, or completion continuation can admit new work. A missing-usage stop names the model call which cannot establish the remaining allowance. Budget-exhausted calls already present in the assistant message receive paired declined results without invoking their tool bodies.

An errored provider response keeps its original failure and any draft. If a usage requirement or the ceiling means the run cannot make another request, Rust publishes that response without issuing the retry hook. The TypeScript reference returns the original provider error in that case. A usable response that lacks required usage still returns the existing usage-policy error.

The offline reference audit distinguishes admission from the final outcome. A natural answer stays completed at the ceiling, with no capacity to accept continuation. A blocked tool batch, retry, or structured final request reports token exhaustion. A warning about unavailable usage lets the already requested tool batch settle, then prevents another model request. A required-usage failure never admits the batch.

### Observed hook sequencing

The reference audit records observation captures and callback execution in the same ordered stream. A before-step hook opens before memory rendering and closes after the application callback. A model checkpoint opens and closes around its callback before adapter dispatch. A tool checkpoint's callback precedes its recorded checkpoint span. When an after-tool-batch hook participates, the tool completion capture follows that callback and precedes the hook's end capture. Completion and turn-end hooks each have a separate span under the run.

The next observation extension needs to retain the pending hook handle and the tool completions it fences. It can publish the appropriate captures in an ordered wave when the hook receipt returns. A structured checkpoint or callback failure closes only the admitted span and never dispatches the next operation. The offline audit records the expected operation counts, callbacks, span parentage, and sequence positions.

### Stream read readiness

The mixed stream workload currently makes 24 event-queue reads in addition to 48 session resumes. An empty queue read registers demand on the Rust queue, and a later session reply may already contain the resulting batch. This puts a separate binding call between a public consumer's demand and the engine operation that can satisfy it.

A waiting public consumer can publish one read credit on the next existing start, resume, abort, or compaction command. Rust consumes the credit once when it has a batch. The publication reports inline events, any later buffered events, and whether the queue closed. The consumer drains a separate binding read only when Rust reports buffered events. An empty queue waits for the next publication in the host. The engine retains its current event and byte checks for both delivery modes.

Cancellation withdraws the credit and closes the queue through the existing run lifecycle. Any earlier queued events remain visible when cancellation preserves pending events. A terminal inline batch is delivered before the consumer observes EOF. Verification needs a reader already waiting, an idle consumer with a filled queue, two publications in one command, cancellation while a reader waits, and a terminal result with a pending buffer. Recount entries for `agent-stream-3x4` and replay all normalized stream outputs before extending the route.

### Closed WASM session lifetime

Closing a run frees the active state but currently leaves the WASM session and its transcript reachable until the VM runs its wrapper finalizer. In the mixed benchmark, four earlier classes of work together raised the WASM linear buffer before team-12 from 19.1 MiB standalone to 82.6 MiB. A diagnostic replay that allowed collection between samples reached 30.1 MiB and restored the isolated timing. The regular benchmark retains its original scheduling.

For a standalone WASM session whose history and memory handles have never been exposed, close can transfer the final checkpoint once and release the Rust handle immediately. The host retains the encoded value and materializes the public snapshot only if requested later. The checkpoint includes a flag for pending unanswered input and the committed and queued history. A closed session with previously exposed views keeps the existing handle lifetime while read and mutation behavior on those views is verified.

The deep-mode reference audit covers a checked draft, an answer supplied after a self-check, a rejected self-check with substantive sibling tools, and the unverified-draft limit. The accepted marker path issues three model requests. It streams the original draft, records the marker in the journal, appends a replacement at the marker's sequence, emits an assistant replacement with the draft's ID, and reports the self-check without charging a tool call. Unverified output stops after three drafts and retains the final text with `completed: false`.

The local scheduler reserves an exclusive slot for the self-check. It performs validation and publication inside Rust and returns the same public tool events. The catalog exposes the generated schema to the provider once. The terminal gate retains the current generation and earlier draft identity, and commits marker replacement in the same journal transaction. The stream filter holds only an unfinished marker suffix at a chunk boundary.

### Managed worker setup effects

The reference coordinator can use a worker template, call a worker factory, and call a worker-session options factory. The owned coordinator can reserve one typed worker address before issuing either callback. Its setup request carries the validated spawn request, parent identity, role, and scope. The host returns plain session configuration and retains only callbacks which belong to the resulting member. Rust validates that the reply belongs to the reserved address and setup generation before making the member runnable.

A model-originated worker spawn parks that tool slot until the configuration reply is validated. A public spawn parks its host call under the same reservation. Cancellation and setup timeout release the same reservation, and a late callback cannot admit a member after it has closed. After a worker starts, its existing member effect driver advances one Rust step per completion batch. A user event callback receives the public stream batches in member order.

## Shared journals and context callback ordering

A caller-supplied `History` can be shared by several sessions and direct turns. Each public history needs one Rust journal identity. Sessions retain the opaque identity and borrow the journal for the duration of a synchronous Rust operation. Session start, resume, abort, injection, and compaction see the latest committed cursor. Since Rust returns its effects before a callback or model request runs, no journal guard is retained during host work. A second session can commit while the first waits for its adapter. The first sees appended rows or a replacement generation before processing its next receipt. Public history rows already materialized keep their identity.

Before a context-enabled model round, Rust issues one resolve effect for each registered section in registration order. A resolver can read the journal through its public history reference. Rust commits its result before issuing the next resolver, preserving visibility between callbacks. Each effect carries the numeric section index, preceding step number, existing revision and text, and the ordered tool touches since the last reconciliation. The host invokes the callback and normalizes its reply at the boundary. Rust keeps the existing node on the same revision or a failed resolve, adopts a new revision without writing when the text is unchanged, and stages a replacement for changed text or a retraction. A bounds failure leaves the previous revision visible. A turn with no registered sections issues no context effects.

The model read deadline applies to the current adapter stream. Rust sets the first wait and checks successive clock receipts against the call origin and the last admitted progress. An early wake re-arms the remaining wait. Model-idle expiry remains active with the existing ten-minute default. A total deadline is present only when configured. A timeout closes the adapter and continues through the same cleanup and request-failure transitions.

### Tool output budgets and caller traces

Tool-result token limits belong to the immutable tool catalog and run configuration. Decode a positive safe-integer limit at ingress. At publication use the smaller of the tool and turn limits. Count UTF-16 code units per text block with the existing estimator. The common in-budget result retains its original blocks and metadata. A result over the limit folds its text into the first text position, retains other blocks and result fields, and uses the existing truncation window and notice before applying the journal byte cap. A spill store needs a separate effect for its save capability and a receipt before publication. Explicit spill-store options continue through the compatibility path until that effect is available.

A caller trace and parent span label the loop trace. The session report and model invocation use the independently opened accounting trace. Keep both values through session start and verify the relationship with the same scripted adapter and observer on the TypeScript baseline and both Rust carriers before admitting explicit caller traces on the owned path.

### User input inside a deep tool batch

The Rust scheduler classifies a built-in clarification as an exclusive control call. It parses questions once, retains the checked request under its call ID, and publishes a user-input request with a broker effect. The driver calls the installed broker, which still owns its GUI or CLI waiters, and returns an answer, deadline, abort, or original error receipt. Rust matches the receipt to the retained request, validates the answer, updates the completion and draft gates, and emits the response before the tool result. A caller cancellation publishes the pending request's abort response and records the turn interruption. The reply does not pass through the generic tool body deadline.

A separate finite deep finalization phase must retain the forced answer and original budget reason while admitting only the completion control. An accepted confirmation keeps that answer without extra work. A failed confirmation leaves the answer available and the run incomplete. The TypeScript recording fixtures cover this phase, including budget-exempt work that must be declined during finalization. This phase and broker effects are prerequisites for removing the remaining deep compatibility admission.

### Remaining callback and composition boundaries

Around-tool callbacks need an addressed continuation. A start publication invokes the wrapper at its normal scheduler position. If the wrapper calls `next`, the host retains the returned promise and submits the slot and continuation ID to Rust. Rust decides whether to invoke another wrapper or the body. When a result is ready, Rust returns a resolution effect for that promise. The driver forwards only the original callback result or thrown value. It must service these receipts while preparing sibling slots. Waiting until the tool batch is ready to settle would deadlock a preparation callback that depends on a running sibling.

A custom tool-error renderer acts after result review and before spill or journal retention. Rust selects only a default error-content row, keeps the typed failure and the result pending, and sends a frozen code/message pair to the renderer. A missing, blank, or thrown rendering leaves the default text selected by Rust. A result published before a user renderer completes would put different content in the event stream and the next model request.

The composition-session entry point currently calls the legacy run factory through the runtime binding. It also supplies several capabilities absent from ordinary sessions. The owned preparation sequence must load persistent memory, resolve request-scoped tool sources, validate conflicts, bind prompt lifecycle hooks, restore skills, and start the model in their current order. A phased Rust admission can request one such effect at a time and retain their receipts for reporting. Runtime tool-source read and cleanup, memory one-shot persistence, and provider correlation belong to the same run lifetime. This is also where the old coordinator's externally supplied workers and collaboration callbacks need to attach.

### Runtime tool-source catalogs

Runtime composition can supply a different tool source snapshot on every admitted
run. The user snapshot callback returns the capabilities for a single generation.
The host keeps those functions and supplies the checked registrations and
`{sourceId, revision}` references together in the run-start packet. The Rust
session retains the static catalog. It builds a run-local catalog only when the
snapshot adds tools, preserves the IDs of static registrations, and rejects a
duplicate name before changing the transcript. Tool execution and terminal
reporting refer to that same generation. A later run starts from the static
catalog again.

Composition also owns an operation lease and can add instructions for one run.
The lease retains cancellation and event-consumer supervision. The run overlay
applies to the first request, forced-step instructions, and trace publication
without persisting in session configuration. Snapshot and logger callbacks remain
host effects. Preparation must run once after lease admission and before the
first model request. Failure must leave the next run free to prepare again.

### Turn work deadlines

A model's idle and total deadlines belong to its read operation. A declared tool
body deadline belongs to its execute effect. The turn work budget is different.
The run checks elapsed work before another model round and again before
scheduling a tool batch. A model reply that has already spent the turn budget
can lead to declined tool results and one tools-off report. It cannot start the
requested tool bodies. A completed answer and an active confirmation window
keep their existing terminal rules.

A configured turn budget needs a clock sample at admission and with each
completion batch. Waiting solely for a person pauses work time. If a person
waits in parallel with an ordinary tool, only the interval after the last
ordinary tool settles is excluded. Record timing transitions at the host
capability boundary and submit them with the batch. Rust owns the counters,
validates the interval, applies the elapsed time once, and preserves the
existing budget reason precedence when more than one limit is spent.

### Runtime lifecycle effects

The composition lease owns the caller signal and settles after public events,
the terminal report, and the result have settled. Run admission preserves this
lease around the same owned engine used by the direct session APIs. Preparation
follows the existing order. Runtime memory loads first, then tool sources are
captured, then the lifecycle opens, then skills are prepared, and then the user
input is admitted. Strict media checks run before sending the first model
request. On exit, memory commits before lifecycle settlement and terminal
publication.

A lifecycle hook registration carries its event, matcher, timeout, background
flag, and failure behavior. Rust selects the applicable wave and validates and
merges the results. The host invokes matching handlers and returns a single
batch. The driver retains opaque argument and result capabilities when a hook can
observe non-JSON data. The checked receipt carries clone failure, the user's
decision, and any replacement data. It preserves fail-closed permission behavior
and detects conflicting replacements even when their JSON encodings are equal.
Rust keeps the background inbox, pending prompt contexts, continuation allowance,
and terminal-claim state. Informational hook events must never enter the model
message projection.


### Loop limits and repeated-call receipts

Keep the last call key, its repeat count, the consecutive error count, and the
bounded suffix window on the run. A checked GuardLimits packet carries the
warning intervals and optional hard limits. At batch admission Rust projects
the count for each call in model order before starting any body. A cycle limit
can block the batch. A repeat limit blocks only the matching slots. Result
publication updates the counters in the same order as the journal.

Keep a repeat-recovery receipt only while it can match the preceding successful
call. Reuse requires the same registration, exact raw arguments, a retained
successful result with no additional context, and an ordinary tool. A Rust
receipt records which slots were recovered. The result's public metadata
cannot change the scheduler's decision. The engine keeps the set of keys whose
recovery already earned a replan, so repeatedly recovering an identical call
cannot extend the turn indefinitely. After the batch the existing guard
precedence selects the terminal reason or a tools-off report.

### Managed worker deadlines

The coordinator validates the configured worker duration once. It attaches
that duration to the worker's host admission. The host arms the timer when
Rust marks that worker ready, so time spent in the queue is excluded. The
timer uses the same cancellation path as the active worker's model and tools,
with a typed deadline receipt. Rust retains the deadline classification across
terminal callback steps. It uses the configured duration to produce the worker
error and the timeout notification, while preserving any partial answer that
was already admitted. The public worker remains failed.

### Legacy execution deletion gate

The forced-runtime runner records an admission whenever the public path calls
the old session run handle, low-level run or turn bridge, or managed team
initializer. The per-file count associates each admission with the capability
selection that reached it. Engine-only runs fail on any of those admissions.

Remove the session-run task and handle, the old agent and turn schedulers, and
the old managed coordinator after the complete native and WASM suites pass with
zero legacy admissions. Remove their bridge arms, generated forwarding methods,
and the internal engine-selection flag in the same change. Move tests of
private scheduling façades onto typed effects and journal replay using their
existing recordings. The final A/B runner exercises the public default entry
points and checks its output digests against the TypeScript reference.

### Confirmation and caller-journal replay

The low-level run publishes the original model reply to its trace spans and
the resolved answer to the public stream. A marker can span several provider
text blocks. The active model round holds only a possible suffix and filters
the public deltas. Rust records an exact reply in the journal before replacing
its visible row with an application-authored assistant message. A non-exact
reply keeps its surrounding text and each block's placement.

An appended user request or delegated task invalidates the current
confirmation and draft before the next receipt is applied. The session
reconciles shared-journal additions at the same borrowing boundary used to
project the current transcript. A turn-end callback runs before the engine
opens a follow-up self-check request. This lets the callback's journal changes
take effect before Rust issues any draft-dependent instructions.

A tools-off final report can contain a stray tool call in the model response.
Rust excludes the call from dispatch and the journaled answer. It distinguishes
unlabelled preamble before the call from answer text after it and keeps the
existing one-retry allowance for an empty report. A stream failure retains
its original failure classification. A forced report with text and a
current accepted deep confirmation can complete while retaining its budget
reason.

### Lifecycle callback admission

Lifecycle registration IDs address the host's actual callback table. A
step can request all matching callbacks for an event. The host preserves
the public input isolation and performs the actual callback, including any
user deadline. It returns one receipt per synchronous registration in a
batch. Rust applies the decisions in registration order, checks conflicting
replacements, and produces the hook operation tally and buffered output.
Arguments and results that require JavaScript identity stay under opaque
value handles. Those handles carry a checked equivalence identity when
several callbacks propose a replacement.

Session preparation requires separate receipts for runtime memory loading,
tool-source resolution, and lifecycle input changes. A source snapshot
failure occurs before caller input is appended. A successful prompt rewrite
commits the existing original-objective policy and the rewritten journal row
before the first model effect. A background callback may resolve during
another run. Its receipt retains the invocation identity, and the owning
session decides when to publish its context or message. Closing and resetting
discard that session's pending background invocations.

### Observed compaction

Automatic maintenance can request model metadata before the Rust journal
selects a prefix. If the plan runs, the summary uses the owning run's model
invocation context. The maintenance effect carries a provider sequence lease
and returns it on success, failure, cancellation, or a skipped plan. Rust
merges delivery evidence from the summary before issuing the next ordinary
model effect. Manual runtime compaction has its own compaction operation.

### Caller-owned memory

Multiple sessions can hold the same caller memory. The shared port retains
one Rust store and releases its guard before calling the model or any user
capability. Adoption imports the existing settings, ordered records, and
next generated identity together. A session controls its own automatic
objective capture and render limit. It can close while another session
continues to borrow the same memory. Public `AgentMemory` and its previously
published items retain their identity.

### Request byte admission

An explicit request limit measures the same descriptor seen by the adapter.
The invariant fields are measured once for each possible model phase at
admission. Rust charges its projected message rows and delimiters against
the remaining allowance before opening the adapter. When a checkpoint
callback is installed, its receipt is applied first. The size check retains
the original request failure classification and retry gate.

### Dynamic tool-source admission

A source-backed run opens its observation root, then Rust pauses with one
`PrepareToolSources` effect. The effect carries the root correlation when one
is available. The driver invokes the registered synchronous source capability
with the run signal and its correlated logger. It retains execute functions in
the per-run callback table and returns one combined registration and revision
receipt. The receipt contains no source implementation or tool result.

Rust validates the receipt ID and source references before extending the
immutable session catalog. Source IDs follow static callback IDs, while
internal control IDs move after the source range. The resulting catalog is
owned by the active run, so changes in a later generation cannot mutate an
in-flight run. The driver updates the adapter's schema projection once from
that same generation. Native tool schemas remain after locally executable
tools in the model request.

The pending run holds the validated caller input until the receipt arrives.
Snapshot failure returns a safe diagnostic plus the original error handle
and publishes a terminal error report with zero attempted provider calls.
Cancellation during preparation takes the abort path. The catalog and
source revision references become visible after validation of the receipt.
The separate program and sandbox callers need their own integration before
the snapshot façade can be removed.

Verification covers refresh recovery, source and local name-conflict
redaction and indices, per-run revision isolation, abort before callback,
malformed and resource-bounded generations, and report/source correlation.
These cases are planned for the next parity run.

### Persisted memory

A session with a configured memory binding issues one load before it admits new
input or prepares dynamic tools. A validated load installs a snapshot in the
owned memory and carries its opaque revision through the run. A missing record
keeps local memory and makes the eventual write create-only. A failed load
clears write eligibility, including under a best-effort binding. The memory
store key stays in the effect payload and out of reports and checkpoints.

The engine freezes the terminal outcome before requesting a commit. It sends
one snapshot and the revision read at admission, then waits for one receipt
before publishing the terminal report. A commit failure leaves the history and
model usage already recorded by the run intact. The executor supplies the
actual dispatch and cancellation facts. Rust uses those facts to distinguish
an aborted load from a commit whose outcome is unknown. Late receipts cannot
reopen the run or retry the write.


### Managed-team delivery generations

A public mailbox read is one carrier entry. The coordinator serializes the
retained records together, and the driver freezes the detached public result.
Idle waits join the promises for actual member effects and observe caller
cancellation. The coordinator tracks readiness, capacity, and the current
generation of each member.

A wakeup first checks the member's availability and reserves a slot when it
would start a new generation. The mailbox commits the message only after
history admission succeeds. A failed admission releases any new reservation.
A wakeup received during an active run first gives that run the chance to
answer the queued input. Deduplicating requests that name the same pending
input keeps the coordinator from starting redundant model calls.

A follow-up retains the member's identity, checkpoint, and callback binding.
It gets a fresh settlement identity so a result already claimed by the lead
does not suppress the new result. A worker close supersedes queued work and
suppresses settlement notices for the cancelled generation.


The fused team carrier needs the same receipt routing as a standalone
session. A provider lease receipt, usage estimate, catalog result, or memory
receipt belongs to the member session even when several members resume in one
batch. A local coordination tool can run inside that batch once its opening
observation is ready. Its completion enters the same session transition as a
caller tool completion, with the team coordinator preserving the member
address and any parked wait. This lets an observed team retain the same span
order as an observed standalone run.


### Session initialization and public views

The remaining session setup count comes from the old façade constructing
its invocation state before the owned engine starts. In the ABI 129 agent
trace, callback setup used 220 native and 302 WASM operations. The session
module and its option reader used 236 native and 258 WASM operations.
Team setup has the same façade cost and an extra instruction projection for
its member sessions. Those counts are fixed for the small run regardless of
how many tool effects it executes.

The final constructor should capture the callback capabilities and caller
ports once, then give the supported configuration to the Rust session.
Normalization, defaults, restore validation, and per-session counters
belong to that initialization. Public history and memory methods retain
the same caller handles where supplied and request a new materialization
only when the caller asks for a view. Reset creates a new lifecycle generation
under the same public owner. Close cancels the active I/O effects and waits
for Rust to settle before detaching snapshots.

### Manual compaction and provider usage receipts

A composition session can inject messages into the owned journal before its first run. Manual compaction must select from that journal. Reading the legacy compactor’s private history after injection can return a false no-op, skip summary dispatch, and leave callers waiting for a cancellation target that was never opened.

The owned manual route uses the existing select and commit commands for planning, receipt validation, and atomic journal replacement. The host resolves model capabilities, reads the summary stream in batches, and forwards the canonical model report. Rust applies the usage requirement before replacing history and constructs the terminal report from the model receipt and operation status. Runtime composition keeps its existing terminal checkpoint and public failure conversion. The summary route stops accepting chunks after cancellation and keeps the fenced model-call report when the iterator returns late.

Model reports may contain validated lower bounds from provider attempts even when a truncated stream never emits final usage. On a model receipt the Rust run accounts the canonical provider report when present. Raw stream usage remains part of the assistant journal record. The abort path uses the same receipts and preserves a confirmed draft if cancellation arrives before any substantive replacement text.

Automatic compaction requires a separate observation transition. A plan can be skipped, so the start span belongs at successful plan selection, before borrowing the observer sequence for the summary stream. The before-step hook span opens first, the compaction span wraps only the selected summary, and memory rendering and hook completion follow the committed receipt. The selection reply should carry pending observer captures with the next effect. That keeps the observer sequence under Rust ownership and avoids synthesizing completed spans after the provider returns.

### Around-tool continuations

The ready tool wave uses the existing Rust slot order. Starting a slot publishes the first around callback and lets later parallel slots start without waiting for the earlier callback. A callback calling next posts one continuation receipt. Rust decides whether to invoke another around callback or the innermost body. The host collects all ready receipts and returns them in one batch. The physical execution timer belongs to the innermost body, so an outer interceptor receives the timeout result through its normal next promise.

Callback and body receipts carry the slot and invocation IDs. A next request also owns its resumption ID. Rust resolves the continuation with the normalized result or original error capability. A detached wave retains any admitted callbacks or bodies still awaiting a receipt. The host stores the caller-visible next promises and runs the callbacks. Rust publishes final results in tool admission order regardless of callback completion order, then uses the established post-tool review and spill path.

## Lifecycle callback waves

Capture the hook registrations with the session configuration and leave the handler and JavaScript regular expression capabilities in the host. Rust selects registrations by event and subject. The driver materializes one payload for the wave, isolates each handler's input using the existing clone semantics, and returns its receipts together. Rust validates the receipt addresses and resolves conflicts in registration order. Each stage can continue synchronously when no handlers are installed.

Session admission handles startup, instruction loading, provider and model route changes, and prompt inspection. The selected route becomes current only after the pre-switch wave accepts it. Inspect retained human prompts by message ID and commit rewrites against their original journal rows. An accepted inspection stays accepted through compaction and history reordering. Inspect newly injected human input before it reaches a subsequent model dispatch in the same run. Reset starts a new lifecycle generation and discards background receipts from the previous generation.

Pre-tool and permission decisions run before body admission. A rewritten argument must pass the same validation as a new input. Post-tool handlers receive the settled result and can replace it before journal publication. Stop decisions run after deep finalization and reuse the existing continuation limit. Tool, stop, compaction, and task notifications keep their current ordering and worker identity. Close, reset, and error receipts pair session start with end and worker start with stop. Append a system message or additional context once, when Rust accepts the receipt. Distinguish route denial, explicit hook stop, hook deadline, and caller cancellation in the public error.

## Managed delivery and followup

A managed mailbox accepts a delivery together with its target journal append. The team validates the sender, target, delivery mode, content size, and any required slot reservation before acceptance. The receipt contains the accepted message and any member ready to start. For wakeup delivery, the team records a monotonically increasing request sequence and claims it only when the member becomes idle and its transcript still has unanswered input. A completion acknowledges the specific sequence it claimed. Messages accepted during the followup stay eligible for a later generation. A rejected or cancelled generation cannot acknowledge a later one.

The host associates the member's user callbacks and I/O with its admitted generation. A new worker generation starts only after the previous generation releases those capabilities. Waiting for idle covers all accepted generations and completes at a stable idle sequence. Runtime close invalidates pending starts before it cancels host I/O. Operations that require an external member or remote endpoint leave the Rust team as effects and return typed receipts to the same delivery transaction.

## Detached around-tool continuations

An around hook may call `next()` and publish its own result before the body resolves. The TypeScript replay started the next model request with the hook's result, then resolved the detached `next()` with the body result. ABI 132 matched the report and actual tool execution on both carriers but rejected the detached promise when the run closed.

Transfer the remaining Rust continuation state into a detached handle when its root result is ready. The same step carries the handle's ticket and ready actions. The host claims the handle once and continues delivering the real user callback receipts in batches. It can do that while the main run advances. Rust still validates each invocation and continuation identity. Parent completion publishes the parent's selected result, while an outstanding child resolves or rejects its own promise with its actual result. Closing the run must keep that capability reachable until it settles or is cancelled. The ordinary awaited around path needs no detached handle.

## Managed control admission and settlement

The public catalog and the model request use the same Rust disclosure state. The host projects public tool definitions from one descriptor batch. It keeps the application tool callbacks and supports pinning request schemas to a disclosure generation. A public managed tool submits its invocation to the coordinator that owns the same tool's model execution. The coordinator returns a result, a wait deadline and the unresolved member ids, or a cancellation ticket. A cancellation ticket identifies one Rust reservation independently of any run-local tool effect id. The host waits for actual worker cancellation and returns the ticket before Rust releases the address. The model path completes this operation through the existing batched team driver.

Batch admission reserves addresses and write scopes against the entire batch before starting any worker. Ready worker requests include their existing member ids. The host can drive them through the team handle without a per-worker binding to acquire another handle. A push batch updates one coverage entry for each settlement and emits one final coverage report in submitted item order. A joined batch holds the tool slot until the barrier resolves and claims the worker outcomes through the coordinator's result ledger. Its returned results follow settlement order. Queued tasks do not consume a worker slot.

Worker definitions, session options and user observers need explicit host effects when selected by callbacks. Rust owns admission, cancellation, and the report and wake decisions. The host returns checked setup receipts and runs real callbacks under their configured cancellation scope. Validation must cover setup that finishes after cancellation, address reuse, self-waits and cycles spanning public and model waits, and a lead observer that settles another worker during a deferred flush.

A request-scoped application catalog supplies its pinned host callbacks as a capability batch. The existing source-catalog receipt is the admission point for names and registrations. Static catalogs can reuse that receipt for the lifetime of the run. Dynamic catalogs must preserve the association of model-visible schemas and tool callbacks until all results from that model request are settled. A later snapshot is admitted at the next request boundary.

A static worker template crosses with team configuration. A factory-backed worker receives a checked setup ticket after roster admission and submits one resolved configuration receipt. Its deadline covers setup only. The worker model deadline starts after the coordinator accepts that receipt. Cancellation retires the ticket before releasing the address. A late receipt can no longer attach a model or replace a newly admitted worker's configuration.

The lead join reserves a wake before the host calls the lead's pending-run entry. Reports produced by actual worker activity can schedule a wake without spending a synthesis retry. The synthetic synthesis prompt is added only when no unread report is present. Once workers and delivery are idle, repeated empty wakes stop at the existing three-attempt synthesis limit. A progress timer and a report acknowledgment use separate tickets. A stopped or replaced schedule rejects late events from either ticket and produces its stop notice once.

A managed lead invocation records admitted worker IDs in its Rust lease. On failure or cancellation, Rust closes the lease's pending queue entries before releasing any active slots. It publishes a single batch of worker cancellations and accepts a close receipt after the host capabilities settle. This keeps cancelled queued work from starting while a running worker tears down. Workers that settled before cancellation retain their outcomes. A caller waiting for quiet can join the in-flight host invocation.

For progress publication, retain numeric run and settlement timestamps alongside the public timeline fields. Rust projects only the selected workers, the tool activity delta since the acknowledged report, and the last tool's bounded path hint. The host arms the timer and delivers the already assembled report to installed observers. A delivery failure returns a receipt to the same schedule. No report may enter model history.

## Direct-turn accounting and report reserves

A direct caller can provide its own accounting port. The driver settles that capability once per model call using the same terminal report and request it received from the adapter. The receipt carries the configured usage disposition with the report. Rust rejects a disposition outside a matching model completion and applies it before admitting any tool body. Timeout and cancellation record the available partial attempt evidence before closing the turn.

The report reserve tracks the maximum observed single-request cost as reports arrive. The reserve can stop work after the current tool batch without walking the accumulated reports. The hard token ceiling takes precedence. A report forced by the reserve carries the existing report-reserve trigger. Explicitly configured tool-budget reminder thresholds are validated once and use the same cursor and live-notice replacement as the defaults.

A configured worker factory accompanies a ready worker in the admission batch. Rust tracks the spawn caller's barrier against the initially ready members. Queued members can wait for a slot without delaying a push response. The host batches factory receipts that settle together and submits them through the member driver. A fast factory can release its worker while a slower sibling is still preparing. The later receipt resolves the original push barrier or advances it to a join on the worker results. Cancellation retires its setup tickets before releasing queue slots.

## Terminal recovery receipts

A configured terminal formatter receives one request containing the original
reason, the public answer so far, and at most eight bounded excerpts from
successful tool results after the latest human request. The engine derives the
excerpts from the typed journal and excludes declined calls, failed calls, and
budget-exempt controls. It also builds the default report and strips internal
control markers before crossing the boundary.

The voluntary completion hook can continue with application content before
recovery. The engine checks recovery before the turn-end hook and again if that
hook admits new input. A yield bypasses the second check. Already-answered
turns and explicit aborts skip the formatter. The formatting receipt carries
the current ticket and optional replacement text. Rust chooses the bounded
fallback for a thrown formatter or empty result, commits the recovery message,
and publishes it without marking unfinished work complete.

## Team observer batches

A team keeps its sequence and member lifecycle facts in the Rust coordinator.
Admission retains the worker context and stable roster identity. Request and
terminal publications retain only the run ID, status, duration, and usage
needed by timeline observers. A batch carries the associated rows after the
roster and journal changes have committed. The host invokes the configured
observers with frozen rows. An observer can reenter through the public API,
where it sees the committed state and can order events by sequence.

The roster view serializes addressable members directly, including an active
lead, pending workers, and each worker's retained outcome. Quiet delivery
returns one committed receipt and can include its accepted-message event in the
same response. Follow-up delivery needs a distinct wake ticket so a worker's
previous host completion cannot clear the new activation.

## Timed tool pipelines with user capabilities

The pipeline deadline starts when Rust admits a slot into its policy wave.
The driver arms the published timer against that slot's cancellation scope.
Permission, checkpoint, interceptor and tool effects borrow that scope. A
body deadline can shorten the remaining timer after dispatch starts. The
result names both the slot and its generation, so a late callback or wakeup
cannot settle the next call that reuses the slot. Rust decides whether a
timeout happened before or after body admission and writes the corresponding
result and accounting status. A user-input wait uses its own timer and keeps
the existing separation from tool work time.

### Follow-up activation receipts

A worker address stays stable across activations. Each activation gets a
checked generation. The coordinator validates a pending follow-up against
roster capacity and write scopes before committing its mailbox and journal
record. Quiet messages create no activation. A wake received while a run
is active remains pending until the coordinator can inspect the committed
answer and latest input. A consumed wake schedules no additional adapter
call.

Member commands identify their generation. A stale command fails without
changing the current run or the other commands in its batch. The coordinator
commits each settlement under its activation identity and keeps the latest
delivered receipt for each worker. The lead's delivery revision never
decreases when an address is detached or reused. These are the facts used
to distinguish a genuine lead wake from a synthesis retry.

### Managed team compatibility controls

The coordinator retains the compatibility control descriptors beside the
lean model catalog. The public tool surface always includes discovery,
retained result reads and quiet messages. Full access adds follow-ups and
waits. The requested model surface controls the model descriptors and the
argument and result shape for closing a worker. Public descriptor reads
and control receipts each use one binding entry.

A model tool can complete a local delivery inside the same coordinator
batch. The receipt travels with the run update. An idle worker activation
can join that publication, while an active worker saves a pending wake. The
coordinator drains parked waits against the ending activation before admitting
a new generation. A preceding user callback can still be unwinding when the
new generation is admitted, so the host waits for its teardown before
starting the next adapter stream. It does this only for replaced activations.
Ordinary readiness requires no extra promise or binding entry.

### Nested program calls and retained results

A program receives a child port only when Rust admits a registered program
tool. The admission resolves its selectors against one capability snapshot.
A host callback can replace a tool during a run. The next model request uses
a new catalog snapshot for dynamic sources, and each child request identifies
the registration generation it observed. A stale child result cannot commit
when the tool changes during execution.

The child port admits one request at a time and counts every request against
the program cap. A separate turn budget charges only a tool whose body is
admitted. Each child step carries an id and a receipt ticket. The step issues
parse, authorization, checkpoint, execution and review effects through the same
tool policy as the parent. The SDK never puts the child's message in the
model transcript. The parent sees the finalized structured value, or the
typed refusal when policy redacts it.

The result store retains the finalized value, provenance, schema verdict
and captured definition generation. A turn-scoped value can be read by the
program that retained it while its definition still matches. The Rust store
owns entry and byte bounds, expiry, and release. Schema checks use the
portable validator over data already converted at the boundary. They require
no further property access or callbacks.

### Input arriving during confirmation

A direct Rust turn and its outer session share one journal. During the
transition, the outer session can forward input through the active turn's
journal handle. Snapshot and unanswered-input reads can also see the queue.
The routing capability is scoped to the active turn and released at terminal
publication or teardown.

A model request that is already open cannot see newly queued input. When
that request confirms a previously accepted draft, the engine publishes the
kept answer first. It applies the queued objective before making the next
policy decision, then projects the queued input after that answer. A budget
or cancellation stop leaves the accepted input in the journal for the next
run.

### Managed worker input and settlement

The coordinator assigns each execution a worker address and generation.
The address remains stable across runs. Effect receipts and result claims
belong to the generation that was active when Rust issued the effect.
Capture the visible controls when the model request opens. A successful
spawn makes the extra controls available starting with the next request,
and they stay available after the worker closes.

Initial spawn tasks are quiet mailbox deliveries. Rust stages the framed
message in the new worker journal, checks the mailbox capacity for the
complete admission, and publishes the accepted record when the roster
admission succeeds. The roster and mailbox publish the admitted batch together. Mailbox
capacity checking scans just the new entries.

A lead-issued follow-up records quiet mail. Scheduling the worker is a
separate Rust operation. A busy worker must keep one FIFO entry per
accepted model task, and an input must first appear in the history of the
generation consuming it. A wait pins the accepted generations at launch,
preserves chronological settlement order and marks which results were
consumed. Later arrivals remain available for a subsequent wait or lead
notice. Interruption cancels queued work and requests a host abort for
any active user effects. The coordinator advances after the cancellation
receipt, ignoring late receipts from the retired generation.

An empty model reply with a terminal-recovery formatter closes the current
model attempt before asking the formatter for text. Accepted steering is
still retained. Assistant publication keeps provider media intact while
the journal can retain a smaller projection if inline generated images
exceed an entry limit. The journal checks the projected size again and
reports a runtime failure if the remaining entry still exceeds the limit.

### Worker input receipts and dependency delivery

Each worker keeps its host and model inputs in one Rust FIFO. An accepted
host message publishes its mailbox receipt immediately and reserves journal
space for the run that will consume it. A model input publishes its quiet
message at activation. Both receive monotonically increasing generations.
The queue can retire a generation without a report. A wait pins only the
generations still accepted when it opens, so a gap left by an earlier
interruption cannot keep that wait open. It returns retained settlements in
their original order. The coordinator reserves results for active waits and
checks delivery per generation before producing a lead notice.

When a worker is ready, its original producer identities resolve directly
to retained results. Rust assembles the bounded dependency context once.
The producer address remains routing metadata and the payload supplies the
evidence. A dependent of a redirected worker receives the replacement’s
result or terminal failure. Closing a worker retires its queued generations
and resolves their waits in the same publication as the close receipt.
When setup fails, the same publication can wake waits without scheduling
another team tick. Steering wakes a lead wait through the existing effect
receipt, preserving the results already received by that wait.

### Model admission and confirmation receipts

Deep mode captures the objective generation when the provider request
opens. It uses that generation for both drafts and self-check submissions.
When input changes the objective during a request, the engine preserves
the already published output. Only a reply to the current objective can
supply the draft or accepted check for a subsequent confirmation.

A turn with an explicit response byte or event cap admits each provider
read before asking the adapter for another. The terminal failure carries
both its public diagnostic and the transport cancellation message.
Provider reads retain the regular batch size when using default caps. An aborted inline
agent publishes the terminal events for an opened model run. If the
caller aborts before any model opens, the inline driver propagates the
caller’s original reason after the engine settles the turn.

### Managed worker configuration and scoped catalogs

A managed run captures the lead’s original callback slots before publishing
its public team catalog. Rust gives the worker a projection of that slot
table. An unrestricted worker retains every inherited application slot. A
restricted worker gets only the approved slots, in the same order and with
their original IDs. Rust caps its team controls at reporting access. Native
tools and the generated skill controls are removed from the request for
restricted workers. The transport uses the same Rust projection for schema
publication and dispatch. If a program is allowed, its nested authority
must also be checked against that projection.

The worker factory is a user effect. A roster reservation has a typed
setup ID and a deadline. A setup receipt must match that reservation
before it can replace the initial worker configuration or open the model.
Queued workers cannot start setup until Rust has admitted them to a slot.
A spawning caller waits for the setups it started immediately, with
queued workers left for later admission. A worker can begin its model
after its own setup receipt even when a sibling factory is still running.
Joins reserve results before any factory runs so a fast sibling’s result
is delivered once. Closing a worker invalidates its setup receipt.

A standalone join returns the admitted batch when its timer, steering
signal, or caller cancellation stops the wait. Rust decides whether to
claim collected evidence or leave it for delivery. Timer and cancellation
effects carry distinct receipts. A stopped host wait must not turn a
successful partial result into a JavaScript exception.

The retained-worker limit runs when Rust admits new workers. Rust checks
the count first and considers eviction only above the limit. It releases
the oldest idle addresses whose latest result has reached the lead and
whose active waits hold no reference to them. Their results remain
readable by execution identity in the bounded archive.

The delegation depth applies both to the lead’s registered controls and
to an inherited application tool with a spawn name. Rust resolves the
limit at admission and returns any filtered callback slots for the
public catalog. A worker’s depth projection can change its spawn
capabilities without changing its native-tool or skill access. Role
restriction and depth therefore travel as separate facts in the
projection.

### Session construction on the public path

The ABI 140 team-3 replay used 48 `coreJsGlue` entries. Their cumulative
time was 2.001 ms native and 3.364 ms on WASM. The four Rust coordinator
`apply` entries took 0.603 ms and 1.384 ms. Callback and session
modules accounted for 408 tracked operations native and 511 on WASM.
The constructor and the public session view still cross the older
bridge around a Rust-owned run.

The session constructor should accept one validated descriptor and
retain its lifecycle, history, and memory in the same Rust handle
used by the driver. The facade can materialize definition, options,
and retained views for public callers. It should retain the original
user callbacks by slot and supply the existing history or memory
handle if a caller provides one. A default session must not create a
second runtime host, journal, or idle lease in preparation for
running on the Rust handle.

### Commissioned dependency result reads

The worker receives the dependency reader only when its admission names a producer. The reader is an internal Rust control with the same schema, report byte cap, and JavaScript UTF-16 offset contract. The dependent retains a shared evidence slot for each commissioned producer. An address reused for a new worker has a new slot. Removing an address or evicting a roster archive entry leaves the dependent's slot available. Settlement and closure update the slot only when commissioned dependents exist. Initial dependency instructions publish once per dependent. Both page lookup and paging happen locally in Rust, with no binding calls or tool callbacks for the read itself.

### Registry lookup at model dispatch

The instrumented agent stream still enters the generic Core dispatcher for adapter lookup. Use a typed Rust route store for the live registry, with insertion order and registration tokens owned by Rust. The TypeScript store retains adapter objects and callbacks keyed by those tokens. Each lookup crosses once and retrieves a single adapter capability. Registry mutation and the run engine share the same store, so replacement and middleware changes become visible immediately. Keep public lookup and registration behavior, including non-well-formed JavaScript route strings and plugin eligibility.

### Joined batch settlement identity

A joined batch captures worker generations when Rust admits the batch, before any member model starts. A settlement recorded while a sibling is still active stays with that join if the worker is subsequently closed or its address is reused. Coverage and results derive from the captured settlement when available. Rust claims only the reports it returns and releases held reports on cancellation.

A basic run ignores a supplied human-input broker, matching mode selection in the original SDK. Its Rust configuration, model catalog, and effect host omit the broker. Deep runs retain the existing broker validation and clarification effect.

A prepared spawn receipt distinguishes setup failure from a worker's model failure. The batch keeps the original address list and captures successful workers' settlement identities before any model starts. Setup failure changes the matching row and its coverage without generating a model report. An actual user factory promise may keep one setup effect pending. Rust holds continuation state and emits the wake when the initially ready setup group is complete. A join's execution timer starts after that setup group, matching the reference coordinator.

A synthesis invocation records its own lead model failure in Rust. The next coordinator publication carries a terminal failure instead of treating the still-unanswered input as a fresh wake. Policy identity for inherited worker tools is captured from the lead and worker capabilities once. Rust verifies it against the retained application catalog before admitting workers, with callback slots preserved for the inherited catalog.

### Configured worker setup

A batch reserves available worker slots before it runs user factories. Queued
workers receive a setup effect when their slot opens. Invocations with a setup
factory retain a continuation while Rust waits for readiness, captures the
results of admitted workers, and releases the caller after the last initial
setup. A worker with a completed setup receipt may start while another
factory is still running. Join timers start after initial setup. Cancelling
before that point releases pending setup receipts and prevents late callbacks
from reopening an address.

The host batches ready setup requests and callback completions separately.
Each request carries the member and monotonic clock. Rust issues a checked
ticket and the normalized worker request. A completion includes the member,
ticket, clock and a typed configured, failed or cancelled receipt. Rust
returns one publication containing the accepted rows, live effects, resumed
waits and timeline events. The host retains the original thrown value until
it can deliver it to the public caller. With three synchronous sibling
factories the regression fixture expects one typed binding entry for the
setup requests and one for their completions.

The timeline follows admission rather than address creation. A reserved batch
address may remain queued without a requested or accepted event. Rust
publishes a request when setup starts and acceptance when the configuration
and initial model input are committed. Setup failure and queue cancellation
have separate rejection receipts. A queued rejection does not emit a slot
release. One publication carries the timeline and readiness effects for the
whole admission boundary.

An explicit host-recorded team outcome belongs to the attached worker identity.
The Rust roster retains its typed status, original text and structured value
separately from the execution receipt that resolves that worker's original
invocation. Page reads leave the report available to each waiter. A waiter
claims the explicit report once, and replacement publishes a new report.
A parked wait can still return its original generation after the corresponding
address is closed and reused.

### External team member effects

A hosted attachment carries an address, agent and conversation identifiers,
delivery capabilities, and an assigned Rust member identifier. The host retains
the session methods or linked transport behind that identifier. A detach or
unlink command targets the identifier, so a late callback cannot detach a
replacement registered under the same address. Host-clock and abort values
travel with the relevant effect receipts.

To deliver a message, Rust resolves both addresses and validates the content,
delivery mode, and mailbox budget before publishing a host effect. An attached
session receives an injection and, for a wakeup, a separate activation after
its current invocation settles. A linked transport receives the framed message
once its prior send completes. Rust charges each reservation until it accepts
the effect receipt or retires it on failure, cancellation, or unlink. The
accepted mailbox record and its observer event use the same retained result.
Managed waits use the admitted generation and captured outcome even if a newer
worker now occupies the address.

Measure local and linked sends with one prepare and one completion call per
external delivery. Local transfers between owned members stay inside the Rust
operation. Keep model visibility separate from the public roster so lean
managed tools preserve their existing target restrictions.

### Program visibility and child execution

The direct-turn replay reached the owned engine for 170 runs on each carrier.
Its two legacy admissions both came from a code-only tool visibility fixture.
The fixture replaces a registered tool between model calls. A normal step
rejects a forced choice once its name belongs to a hidden source. A forced-final
step validates the tools-off choice instead.

A model catalog receipt carries one list of tool registrations alongside the
program metadata for the same slots. Rust retains the full catalog for child
admission and returns the visible slots for the request. A program admission
pins the granted generations and attaches a typed program identifier and
catalog to the parent tool execution effect. Child receipts cover parser output,
policy callbacks, checkpoint, body result, and post-result review. The parent
scope owns cancellation and serial child admission. A receipt arriving after
the scope closes cannot modify the run. Rust charges the parent and the actual
non-exempt child bodies and owns the terminal result and retained evidence.

A child interceptor that calls `next()` submits its continuation receipt to
the same Rust continuation state machine as an outer tool. The Rust engine
charges the child when it publishes the body effect. A callback that returns
without invoking the body leaves the child budget intact. The host retains
only the callback capabilities and the promises exposed by `next()`. The
child checkpoint carries the parent call ID. A thrown catalog authority
check is returned as a failure receipt and latches the parent failure even
if the program catches the original exception.

Image retention needs two separate Rust transactions. Request projection
reuses measured image metadata and cached placeholders for unchanged
history rows. Persistence applies replacements and updates byte counters
in the history append transaction. It also replaces the duplicate image
references in tool-result content and additional context before enforcing
the stored byte limit. A custom placeholder receives one ordered batch of
source facts, without image bytes. Its receipts must validate before any
write commits. In-run additions and surface replacement invalidate only
the affected cache entries.

Ledger limits apply at admission of an operation or model report. The
byte cap includes new operation start and end records and usage
projections. Rust must charge at the corresponding transition rather than
reserialize the terminal report. A rejected record leaves all remaining
budget and counters intact and attaches the same failure code and partial
report as the existing API.

### Cancellation of an admitted spawn batch

The initial setup barrier covers workers that own setup effects. It can
release before later addresses leave the queue. A cancellation request instead
covers every still-unaccepted address belonging to that batch. Rust takes
that set from the batch's member generations and the admission timeline. It
retires the group before dispatching the next FIFO wave. The cancelled rows
appear in the returned coverage deficit. Running workers remain available
according to the existing join and cancel semantics. Cancellation during
disposal uses the same retirement path.

### Deterministic team disposal

The managed driver waits for actual cancellation effects and closes the lead.
The lead hands back its public checkpoint before the team releases the
session. The existing `finishDispose` call then drops completed sessions,
stream queues, worker reports, mailbox reservations, and wait state in Rust.
Keep only the state required for the disposed team's public views. A retained
lead or history reference reads the detached checkpoint. The team disposal
promise remains idempotent.

Measure repeated managed rounds with the standard A/B runner and its exact
digest comparison. A separate no-yield probe records WASM linear-memory
capacity before and after each sample. WebAssembly memory does not shrink
after disposal. Reuse of freed space should appear as a plateau once the
same workload has reached its allocation high-water mark.

### Program child terminal values and public trace delivery

A fatal child tool policy outcome closes the child port and latches the
original throwable for the parent run. The child call returns the public
tool-failure value. The next child call returns `PROGRAM_CLOSED`. Program
source authority failures keep their existing throwable behavior.

The public trace iterator and an installed observation port have independent
subscriptions. Rust opens a child's public span under the active parent
tool's span ID and closes it on the typed child receipt. Both events use the
run's existing byte- and count-bounded queue. The program packet marks when
a trace event was queued so the existing driver can wake the iterator.
The marker shares the child start or completion call and the driver
performs no additional Rust call to publish the trace. Runs without
tracing skip the stamp and publication work.
