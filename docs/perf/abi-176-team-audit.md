# ABI 176 team boundary audit

Source ranges include comments, imports and whitespace. Counts use the project's unchanged `countLines` algorithm. The eight files total 1,782 handwritten code lines. That misses the 450 target by 1,332. The shared batching helper grew by 25 more lines, included in the net core change. The audit distinguishes the necessary host operation from the remaining SDK policy. A live API dependency does not establish that all the surrounding code must remain in JS.

| Driver | ABI 175 | ABI 176 |
|---|---:|---:|
| run-managed-team | 782 | 685 |
| run-team-sessions | 358 | 283 |
| run-linked-team-effects | 287 | 217 |
| drive-managed-member | 147 | 140 |
| run-team-member-effects | 97 | 84 |
| run-team-progress | 77 | 67 |
| run-lead-synthesis | 154 | 133 |
| run-worker-setup | 202 | 173 |
| run-team-setup-batch | 40 | 65 |

## Managed team

| run-managed-team.ts | Reason for host execution | Limits on a Rust plan and remaining work |
|---|---|---|
| 1–43 | Imports, type references | Host module linkage. No runtime policy in imports. |
| 44–84 | Synchronous option getters, JS constructors, observers, hold promises | Rust computes the deadline, observer order and inheritance. Creating the live lead and optional template must interleave with getters. Observer registration and initial template materialization remain coupled to the host. |
| 85–123 | Registry identity, prototype override checks, closures installed on the lead | Rust cannot observe the identity of a replaced method. The shared identity fallback and initial capability table could be specified in the configuration schema. |
| 124–167 | Lead promise identity, actual mail dispatch and worker slot retention | A live observer can still own the lead after Rust has published its terminal result. The Rust publication specifies mail and wake order. The host still checks live idleness, rebinds the transport and clones lifecycle callbacks. |
| 168–201 | Invoke the factory or worker, retain setup promises and abort scopes | The controller cannot cross as plain data. Choosing to return an existing promise requires returning that exact object. Worker execution and timeout setup remain in the host. |
| 202–260 | Steering listener, user wait callback, public catalog, promise races | A user's thrown value and AbortSignal.reason must compare by identity. Interrupt classification and selection of the promise race could be further planned. |
| 261–304 | Subscribe/unsubscribe, progress observers, invocation wait, board hooks | Roster and observer handles are live JS objects. The board hook argument shape and observer count transition can still move. |
| 305–360 | Caller-owned send overrides and reservation keys, original throws | The reservation is a WeakMap keyed by the exact request passed to sendMessage. Dependency delivery and failure propagation still require host continuations. Rust could plan the next delivery from the receipt. |
| 361–402 | Synchronous throws, callback delivery, markPending and factory await | Rust returns the admission, hold, setup and ready list. Conditional release after a failed markPending and setup rejection still mix policy with user exception identity. |
| 403–442 | Retained cancellation promise, lifecycle callbacks | Reentrant cancellation can populate a promise while the user override runs. The close choice is Rust-sourced. Exactly-once invocation and closing slot bookkeeping remain on the host. |
| 443–487 | Stable dispose promise, close and abort handles, settlement, frozen snapshots | Rust returns the teardown plan and terminal data. The active promise list and linked-error precedence are still assembled here. |
| 488–559 | Public method calls, linked callback invocation, cancellation and idle promises | The host can see whether the live promise changed while awaited. Routing by lead name, peer presence, local fallback and wait ticket retirement can be expressed in Rust. |
| 560–607 | Prototype method preservation, exposed session options, caller roster reuse | Only the host can compare user replacements and preserve the original receiver. Publishing the collaboration surface and waiting for stable promise membership remain mixed. |
| 608–655 | Awaiting results, injected user text, controller replacement | Active and quiet choices are planned. The host retains closing promises and still handles subsequent wait and teardown order. |
| 656–689 | Abort reasons, timeout sources and Promise settlement | Timeout and cancellation must compare against live thrown objects. Rust could select the resulting wake kind after a Boolean capture. |
| 690–711 | Synchronous constructor dispatch and receiver WeakMaps | The generated admission checks read in order. Invalid receiver and method lookup errors still originate in the façade. |

## Session and peer effects

| File and lines | Reason for host execution | Limits on a Rust plan and remaining work |
|---|---|---|
| run-team-sessions 1–53 | Typed callback, parked promise and transport declarations | The typed wire has moved. Live resolver closures cannot cross. Membership and running flags still duplicate some Rust state. |
| 54–93 | Batch dispatch and asynchronous redirect cancellation | The host must associate each publication with actual JS resolvers and settle redirections after cancellation. Rust supplies publication order. A pending redirection could instead carry a Rust-owned continuation id. |
| 94–142 | Immediate throws, Promise resolution and binding a stream | Duplicate and unavailable members are checked before scheduling the microtask. Some synchronous checks can move with a revised admission boundary. |
| 143–210 | Timer, abort listener, promise reaction and stream receiver | Only JS can remove callbacks or discard a queued timer before its microtask. Selecting whether to supersede a timer and ordering cleanup still involve JS decisions. |
| 211–303 | Setup batch callbacks, binding handles, admission throws and disposal | A transport closes over the actual engine object. Port availability checks, error materialization and the duplicate membership set remain portable in part. |
| run-linked-team-effects 1–69 | User transport, signals, peer identity, deferred response | The generated registry binds callbacks once and owns peer release order. User reasons and response resolvers remain host values. |
| 70–121 | Promise-tail ordering, session injection and user transport execution | A transport can outlive its cancellation. The next operation must see that pending promise. The choice of whether to serialize can still be returned with the Rust effect. |
| 122–176 | Event publication, frozen result, caller exception identity, attached session wake | Rust supplies the outcome and generated error routes. The idle session is mutable during whenIdle. Rechecking unanswered input, completion ownership and chaining wake effects remain host decisions. |
| 177–234 | Await live activity, cancel, dispose, enumerate attached sessions | JS supplies isRunning, abort controllers and teardown promises. The active-set aggregation and associated timeout policy can be more directly represented in Rust. |
| run-team-setup-batch 1–end | Shared resolver address check and microtask queue | Changed helper outside the eight-file sum. It protects live promises against a missing, duplicate or foreign reply before settling any callback. Draining mode is an SDK scheduling decision. |

## Worker, lead and progress effects

| File and lines | Reason for host execution | Limits on a Rust plan and remaining work |
|---|---|---|
| drive-managed-member 1–55 | Session, registry, definition and tool identity | Rust selects discovery. The host still selects the concrete tools and builds the callable schema list and request overlays. This can be planned with a stable catalog handle. |
| 56–96 | Program callbacks, tool references, discovery and compaction | Binding closures must use the exact owner and access signal and session data lazily. More of the option projection can be generated. |
| 97–142 | Stream delivery, public response freezing and error identity, WASM release | The response may be exposed while the visitor still runs. Delivery selection, final error precedence and receipt fields can be planned. |
| run-team-member-effects 1–44 | Deferred promises and predecessor chaining | A user call can still be settling when a successor is ready. Generation rejection and predecessor selection can move to a coordinator ledger. |
| 45–93 | Callback invocation, abort delivery and Promise.allSettled | JS owns synchronous throws and identity comparisons. Generational cancellation traversal is still host-side. |
| run-team-progress 1–52 | Actual timers and user observer callbacks | Rust owns the schedule, tickets, event payload and stop reasons. The host matches timer handles and clears them synchronously. |
| 53–75 | Public synchronous throws, dates and result identity | Rust classifies the error. The generated view materializes the ISO date through JS Date. JS returns the original parsed argument. |
| run-lead-synthesis 1–35 | Engine and callback handles, awaited cancellation | Rust determines closing members, publication order and ready effects. The host calls the cancellation callback before confirming. |
| 36–96 | Lead session and observer liveness, pending results, deadline and errors | Rust owns synthesis reservations and budget. JS retains the latest public response, orders interim promises and still handles deadline and error precedence. |
| 97–149 | First lead call, promise identity and joining | JS has to return the same pending promise and preserve original throws. Active-run rejection and exit cleanup can be planned more completely. |
| run-worker-setup 1–54 | Live callback tables, binding identity, hook getters | JS alone can compare callback and array identity. The classification of shared and asynchronous hooks remains partly on the host. |
| 55–87 | Cloning definitions and constructing real sessions | The generated worker plan selects strip, clone, reuse or override. The host performs object spread, native constructor calls and application of the instruction suffix. |
| 88–127 | User factory thenable assimilation and getter order | JS must read then once, bind this and preserve microtask and abort behavior. Template eligibility is generated from Rust. |
| 128–196 | Timers, two ordered user factories, overlay identity and close callbacks | Setup admission, timeout and settlement use Rust plans. Assembly of the two outcomes and host cleanup still mix decisions and callback execution. |
