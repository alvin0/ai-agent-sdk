# Arch9 team decision inventory

Line numbers refer to the arch9 source under `packages/core/src/internal/rust-host`. The Rust paths below are relative to `rust/core/src/run_engine/session/team_sessions`. The shared executor consumes each plan synchronously up to a real promise. There is no SDK retry of a failed worker factory, user callback or transport. The waits that repeat below observe a new pending operation or a new Rust deadline.

## run-managed-team.ts

| Lines | Decision and ordering | Remaining host work and open decisions |
|---|---|---|
| 1–164 | Capture inherited tools, template/factory precedence, roles, identity, mailbox limits, collaboration, lead options | Live property order, spreads, tools, duplicate role map and synchronous exceptions. Role and worker-origin decisions use existing Rust admission functions. The conditional capture order and inheritance projections still run in JS. |
| 165–227 | Initialize team and lead, observer registration, setup flags, custom delivery and cancellation, public roster reuse | `coordinator` admits configuration. Constructor, identity comparison, user observers, random ID, clock, hold release and activation callback remain host work. Defaults for the lead name and dispatch success folding still run here. |
| 228–317 | Worker registration, predecessor drain, setup, timeout start, follow-up activation, lead wake and mail ordering | Rust issues generations, wake batches, preparation and cancellation requests. A slot carries the transport, user definition and a promise. JS guards against stale handles, shares factory promises, retains prepared credentials and starts the timer after setup. Wake-after-mail still uses a JS continuation. |
| 318–407 | Control, steering interruption, board route, observers, synthesis, delivery drain | Rust control and lead-join state choose targets and next steps. Host races live promises, wires abort, retains subscriptions, waits for deliveries and tracks controls. The choice between a user wait and a local pending promise and the second wait for deliveries are still in the host. |
| 408–474 | Board hooks, public lookup, reserved mail, delivery failure | Rust stages and commits mailbox reservations, dependencies and the timeline. Host preserves request identity across custom sends. It still decides when to discard late replies and when to submit the dependency. |
| 475–523 | Direct spawn | New `coordinator/local/launch.rs` orders registration relative to the timeline and intercepted delivery, optional hold, prepare, activation and join. Rust issues the steps in the admission packet. User delivery can complete the request early. JS still compensates failed holds and aborted setup by closing the worker. |
| 524–563 | Per-member close | Rust reserves cancellation and closes or detaches the worker. Reentrant user cancel, shared close promise, lifecycle callback and the order between cancellation, end and removal still have a host continuation. |
| 564–599 | Team shutdown | New `disposal.rs` steps stop progress, abort, start transport and member drains, optionally end lifecycles, close the lead, join synthesis and controls, seal, then propagate transport failure. JS retains promises and error identity, waits with allSettled and installs the terminal view before publishing the error. |
| 600–699 | Lead run, member waits, mail, follow-up, wake, beginWait, outcome, link, detach, instructions and cancellation | Rust owns wait-cycle detection, mailbox routing and outcome storage. JS checks signal state and current promise identity, resolves the capability by name, and keeps a reusable public receiver. Lead reentry errors, idle recheck and custom cancellation dispatch remain here. |
| 700–787 | Surface lease, collaboration, public waits, steering, quiet, progress and removal | Live method identity and prototype shadowing, getters, observer handles and promises stay in JS. The repeated all-member idle check, steering interruption and removal guards have host branches. |
| 788–end | Wait deadlines and facade attachment | Timer/abort cleanup, WeakMap identity, synchronous errors and receiver installation. Timeout and admission modes consume the existing compiled Rust plans. |

## run-team-sessions.ts

| Lines | Decision and ordering | Remaining host work and open decisions |
|---|---|---|
| 1–75 | Batch ready commands, settle workers, publish | `commands/settlement.rs` now requests all applicable worker-text reads before idle coordination reads and sets skipped defaults. Host reads each live getter, returns booleans or null and releases the Rust publication in finally even when a getter throws. Microtask batching and resolver-address guards remain in JS. |
| 76–138 | Resume, admit, progress, redirect, reply, external ports | The Rust session map is authoritative. No second membership set or retire sink. Rust validates regular commands in `commands/codec.rs`. `SharedTeam::has_member` checks delayed redirects and external ports without allocating a wrapper. JS ties a receipt to a pending resolver, prevents replacing a queued promise and reports missing host capabilities. |
| 139–223 | Drive, park, abort, interrupt, reschedule, close receipt, terminal | Rust determines the wait effect, target and remaining time. JS retains the resolver, stream binding, signal subscription and timer. It still handles queue replacement, pending-run protection and cleanup around the shared publication executor. |
| 224–end | Transport, setup, control, admission, shutdown | Host closures bind live ports, error identity and setup receipts. Pending promise guards protect teardown. Rust admits, retires and validates workers and owns the detached terminal packet. |

## run-linked-team-effects.ts

| Lines | Decision and ordering | Remaining host work and open decisions |
|---|---|---|
| 1–100 | Attach, retire, reserve, abort, schedule, serialize sends | Rust owns the lease queue. JS keeps callbacks, result promises, transport tails and AbortController instances. An aborted transport can outlive its Rust send lease, so the next user send still waits for its actual promise. |
| 101–154 | Inject or send, commit, reject, publish, wake, next send | New `coordinator/linked_transport/settlement.rs` emits an ordered settlement for accepted, rejected, cancelled and throwing calls. Only invalid returned results create a new error. Original exceptions remain live references. Rust suppresses new work on shutdown. Host checks identity again after synchronous observer reentry. |
| 155–end | Attached wake, idle, cancellation, disposal | Rust owns wake tickets. JS calls whenIdle, checks for unanswered input, invokes runPending, notifies observers, rotates abort controllers and bounds the wait for live callbacks. The decision to run an attached session, the idle recheck and disposal iteration still run in JS. |

This is a partial conversion. The remaining host branches above include policy and scheduling that could still move into future Rust transitions. The inventory does not classify all remaining TypeScript as irreducible.
