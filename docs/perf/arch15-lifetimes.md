# Arch15 lifetime audit

Base 12e6788d. Paths below are relative to packages/core/src/internal/rust-host. Locations refer to that revision. The owner column is the starting owner. Existing Rust ownership is excluded from the decision count.

| File and lines | Decision and owner | Inputs | Observable order and migration plan |
|---|---|---|---|
| run-managed-team.ts 49–165 | Worker option capture, inheritance and delivery hooks, mixed | options, prototypes, roles | Preserve conditional and repeated getters. Capture precedes leases. No eager option reads. |
| 174–201, 247–275 | Observer admission, hold release, worker readiness and delivery retention, mixed | member, observer, pending send | Hold resolves before deletion and readiness. Move the release sequence. Keep promise identity in host. |
| 291–356 | Member installation, setup and control tracking, TS | capability, signal, operation | Register before exposing. Delete control before disposing scope on either outcome. |
| 378–385, 427–476 | Observer registration and reserved mail, mixed | observer identity, delivery receipt | First/last observer decided in Rust. Delete reservations in finally, before acknowledgement. |
| 476–524 | Spawn stages, Rust. Hold failure and setup failure, TS | hold, abort signal, setup rejection | On failed mark release before close. Read abort only after setup rejects. |
| 525–600 | Close join and membership removal, mixed | closing task, custom cancel, terminal roster | Preserve shared task, cancel before removal, always forget closing task. Rust already issues disposal plan. Release capabilities before terminal view. |
| run-engine-effects.ts 112–185 | Tool argument generations, current head and timer retirement, TS | slot, argument id, prior revision, timer | Rewrites keep earlier handles. Detached completion must not delete newer head. Rust record should issue release ids in newest-first order. Delete timer before disposal. |
| 185–265 | Policy ownership, promise tracking, around wave, mixed | previous policy slot, active task, wave | Reuse matching policy or close previous first. Close interceptor before abort, dispose, argument drop and drain. Read active size after abort. |
| 266–346 | Detached arguments and timeout cleanup, TS | retain flag, deadline reply | Keep retained args. Timeout retires timer before arguments. No extra await for sync completion. |
| 356–430 | Metadata, policy release, prepare, mixed | tool slot, pipeline, definition | Old timer ends before new timer starts. Preparation can throw before argument replacement. |
| 432–566 | Program retention, task handoff, tool release, mixed | program, checkpoint, tool review | Existing Rust admission and retention. Keep user call synchronous and checkpoint before tool. |
| 617–660 | Publication expiry and shutdown, mixed | retiring ids, open programs, timers | Rust already sends retiring ids and shutdown edges. Order the inner checkpoint/timer/policy and slot cleanup in Rust. |
| run-team-sessions.ts 57–134 | Queue flush, fault routing, mixed | ordered member waiters, reply | No user callback before validating addresses. Keep queue microtask and live resolvers. |
| 142–161, 207–228 | Occupancy, TS | member, active, stream, terminal | Duplicate rejects before stream bind. Bind before occupying. Clean parked waiter before freeing occupancy and resolving or rejecting. |
| 161–206 | Park registration, interrupt, timeout and cleanup, mixed | signal, timer, pending command | Park before reading aborted. Subscribe before arming. Never double-submit a queued timer. Delete park before clearing timer and removing listener. |
| 251–315 | Port disposal and removal, TS with Rust roster | running and queued flags, disposed | Never clear a busy team or free twice. Engine clear must succeed before marking disposed. |
| run-host-executor.ts 226–245, 346–366 | Publication handoff and host wait, TS | waiting, terminal, deadline, signal | Publish before park, retire before schema projection, clear timer before unsubscribe and settlement. Shared file additive edits only. |
| run-linked-team-effects.ts 36–81 | Send reservation, retirement, ordered tail, TS with Rust send ids | live work, signal, tail identity | Register before checking signal, unsubscribe before dispose. Remove pending before rejecting. Never release another tail. |
| 124–154, 195–215 | Peer completion, cancellation and disposal, mixed | pending, peer, reason | Missing completion is stale. Install successor controller before synchronous abort. Snapshot each active set before abort. Rust already sequences receipt publication. |
| run-engine-model.ts 27–55, 90–125, 167–295 | Model deadline, scope and teardown, mixed | deadlines, open request, iterator | Preserve timeout versus abort precedence and teardown. Lane C owns this file. Restrict lane A to enclosing shutdown order. |
| run-session-lease.ts 22–85 | Lifecycle release and checkpoint retention, mixed | tracker, image policy, engine | Unregister before notify. Seal before getter, retain before free. Existing recovery/finally edges stay intact. |
| 87–134 | Cancel/reset/close and observer handoff, mixed | active, sealed, closing, owner | Rust already chooses release plan. Split dropping state, history exposure and memory exposure. Store joining promise only for pending close. |
| 136–201 | Idle subscription and checkpoint read, mixed | signal, observer, retained snapshot | Rust selects idle route and snapshot source. Unsubscribe before idle resolve. Preserve lazy snapshot materialization. |
| run-lifecycle-wave.ts 29–68 | Callback and background receipt lifetime, TS | async registrations, aborted | Per-session controller. Reject late receipts after abort. Abort before discarding receipts. |
| 91–137 | Hook cancellation and timer cleanup, TS | background, foreground abort, teardown | Preserve short-circuit reads. Start timeout before callback. Register before checking abort. Clear timeout, release listener, then dispose scope. |
| run-tool-batch.ts 9–92 | Settled slot and program retirement, mixed | task, program, timer, fault | Consume started slot before await. Delete close and deadline before invoking close. Preserve existing Rust drain and wave plans. |
| 93–110 | Teardown deadline, TS | aborted, pending promises | Capture allSettled first. Only aborted drains race timeout. Clear in finally. |
| run-effect-capabilities.ts 19–76, 103–132 | Checkpoint request lifetime, mixed | id, retained input, failure | Existing Rust decides remembering. Consume only the matching id before dispatch, release at shutdown. |

## Revised scope

Only the two records that own live data in Rust are retained. The earlier plan to compile boolean facts to static effect lists left the deciding state in JavaScript. Those selectors, sequences, generated branches and their interpreter sites were removed. The table above is the pre-implementation audit, including proposals that did not ship. Existing synchronous cleanup remains direct host code.

| Lifetime decision | Previous owner | Final owner | Host responsibility |
|---|---|---|---|
| Allocate each tool argument revision and link it to its predecessor | run-engine-effects.ts nextTool and Capability.previous | ArgumentLeases::acquire | Keep the actual user callback context keyed by the returned id. |
| Choose which revision receives metadata | run-engine-effects.ts slotArguments | ArgumentLeases::current | Attach the live metadata to that capability. |
| Select the revision chain to release, reject wrong-slot tickets and protect a newer head from a stale release | run-engine-effects.ts forget | ArgumentLeases::retire | Delete the returned ids in their supplied order. Release the WASM book during shutdown. |
| Admit a member drive across the host handoff and guard against a second stream binding | run-team-sessions.ts running Set | JsonTeamSessions::acquire_drive | Supply the optional live stream. Reject duplicate admission with the existing error. |
| Record completion and answer whether a member or the entire team is occupied | run-team-sessions.ts running Set | JsonTeamSessions::release_drive and drive_busy | Report settlement before resolving or rejecting the host promise. The pending command queue is still host-owned. |

The host still determines when it observes a completion or invokes a cleanup call. Timer, hold, cancellation, checkpoint, exposure and listener logic did not move in this snapshot. Shared executor and model files are unchanged.
