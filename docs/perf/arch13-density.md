# Arch13 ownership density on int27a

The TypeScript 6 AST scan at e6156a5c counts nonblank, noncomment lines in top-level statements except imports, type declarations and re-exports. It excludes declaration files and generated headers. Across core it counted 10,171 logic lines and 11,847 statement lines. The repository share counter uses different exclusions and reports 11,663 hand-written core lines and 17,384 generated executable lines. The table covers all 68 files with at least 40 logic lines. Bare filenames are under packages/core/src/internal/rust-host. Other paths are relative to packages/core/src.

Logic is measured. Internal is a review estimate of the lines concerned with SDK state, data projection and decisions, including those interleaved with host work. Effects counts distinct host actions on one representative operation, once each, including observable input capture and object publication. It is a static estimate, not an invocation trace. Density divides internal lines by effects. A repeated callback counts once for that role. Optional features may execute none. This overestimates movable code in paths with conditional getters, host identity or a pre-existing Rust plan.

A = agent-3x4, S = agent-stream-3x4, T = team-3, P = program-4, E = compact-empty, M = compact-manual. An asterisk marks a conditional path in that family. C means cold for these benchmarks. Hotness is conservative by call path. Files owned by other lanes appear for comparison only.

| File | Logic | Internal ≈ | Effects ≈ | Density | Path | Operation | Host actions | Remaining SDK work |
|---|---:|---:|---:|---:|---|---|---|---|
| history-batch.ts | 193 | 84 | 2 | 42.0 | M* | Capture history replay | caller reads, detached clone | widths, tags and replay eligibility |
| run-engine-session.ts | 564 | 201 | 5 | 40.2 | ASPMTE | Open and run session | registry, signals, model, promise, public response | eligibility, system selection, restore, run flags, attachments |
| primitives/json-check.ts | 78 | 39 | 1 | 39.0 | APST* | Probe JSON graph | reflect caller descriptors | lossless classification |
| run-engine.ts | 47 | 38 | 1 | 38.0 | ASPMTE | Check session eligibility | ordered options reads | mode, usage, image, lifecycle and trace validity |
| initial-history.ts | 70 | 23 | 1 | 23.0 | M* | Seed history | caller reads | snapshot consumption, admission |
| grant-admission.ts | 75 | 23 | 1 | 23.0 | P | Capture child grants | caller reads | allow list and duplicate admission |
| run-engine-effects.ts | 580 | 158 | 7 | 22.6 | ASPMT | Run one tool cycle | prepare, permission, execute, review, timer, abort, result | slot lifetime, timer ownership, catalog generation, cleanup |
| run-managed-team.ts | 762 | 215 | 10 | 21.5 | T | Coordinate a worker | factory, session, delivery, wake, timer, signal, observer, lifecycle, join, public worker | options, leases, holds, dispatch, terminal roster |
| run-team-sessions.ts | 267 | 84 | 4 | 21.0 | T | Schedule member publication | resolve, signal, timer, observer | member occupancy, parked waits, fault selection |
| route-admission.ts | 64 | 19 | 1 | 19.0 | ASPMTE | Admit routes | adapter capture | registration and route facts |
| run-model-input.ts | 50 | 18 | 1 | 18.0 | ASPMT | Prepare request | capture request fields | request byte limits and schema widths |
| run-turn-port.ts | 318 | 87 | 5 | 17.4 | ASP | Open direct turn | registry, hooks, stream, abort, result | inline eligibility, tool selection, terminal validation |
| run-tool-batch.ts | 105 | 33 | 2 | 16.5 | ASPT | Settle tool batch | promise join, timer | settled slots and metadata |
| registry-route-store.ts | 76 | 28 | 2 | 14.0 | ASPMTE | Register adapter | identity capture, callback | named route store |
| run-worker-setup.ts | 171 | 55 | 4 | 13.8 | T | Prepare worker | factory, options callback, abort, session | inheritance, reuse, overlay and failure |
| run-engine-compaction.ts | 219 | 78 | 6 | 13.0 | EM | Summarize session | hook, stream, abort, timer, estimator, report | summary status, correlation, teardown and fallback |
| run-team-catalog.ts | 63 | 25 | 2 | 12.5 | T | Expose control catalog | catalog callback, public tools | allowed names, precedence, snapshot visibility |
| agent/tool/schema-snapshot.ts | 81 | 25 | 2 | 12.5 | APST | Snapshot schema | descriptors, clone | bounded admission and UTF widths |
| run-host-executor.ts | 357 | 62 | 5 | 12.4 | ASPMTE | Drive host publications | promise, abort, timer, event delivery, response | publication and terminal handoff |
| run-observation-effects.ts | 114 | 37 | 3 | 12.3 | ASPMT* | Publish observations | observer, scope, public record | sequence receipts and correlation |
| tool-admission.ts | 88 | 24 | 2 | 12.0 | APST | Define tool | ordered getters, public definition | field types and limits |
| run-entropy.ts | 54 | 11 | 1 | 11.0 | ASPMTE | Allocate IDs | random source | encoding and retries |
| plain.ts | 56 | 11 | 1 | 11.0 | C | Capture plain data | descriptor reflection | safe snapshot routing |
| embedding/result-transport.ts | 41 | 11 | 1 | 11.0 | C | Receive vectors | typed buffer | numeric checks |
| history-host.ts | 68 | 20 | 2 | 10.0 | EM | Attach history | public history, observer | limits and commit projection |
| composition/embedding/call-driver.ts | 191 | 50 | 5 | 10.0 | C | Execute embedding call | adapter, transport, abort, observer, result | batch leases and failure mapping |
| run-engine-model.ts | 245 | 48 | 5 | 9.6 | ASPMT | Pull model batch | adapter, iterator, abort, timer, report | deadlines, scope and teardown |
| primitives/snapshot.ts | 70 | 19 | 2 | 9.5 | ASPMT* | Seal snapshot | clone, freeze | detached graph eligibility |
| history-images.ts | 84 | 19 | 2 | 9.5 | C | Retain images | image callback, public history | retention updates |
| run-engine-stream.ts | 150 | 28 | 3 | 9.3 | S | Deliver event stream | iterator, promise, public event | reader state and completion |
| run-linked-team-effects.ts | 199 | 55 | 6 | 9.2 | T* | Deliver to linked peer | send, publish, inject, signal, join, timer | pending retirement, order, cancellation |
| run-tool-policy.ts | 183 | 36 | 4 | 9.0 | A*S*T* | Drive policy stage | user policy, approval, abort, result | policy cleanup and rejection |
| run-team-setup-batch.ts | 57 | 18 | 2 | 9.0 | T | Batch setup receipts | microtask, resolver | address validation, pending slots |
| run-session-lease.ts | 173 | 45 | 5 | 9.0 | ASPMTE | Release session | abort, join, lifecycle, tracker, snapshot | release flags, exposure, checkpoint shape |
| run-engine-registry.ts | 64 | 18 | 2 | 9.0 | ASPMT | Bind engine registry | adapter lookup, callback | transport eligibility |
| run-program-host.ts | 171 | 43 | 5 | 8.6 | P | Host nested program | program callback, child, timer, abort, events | children, grants and teardown |
| run-lifecycle-wave.ts | 138 | 34 | 4 | 8.5 | C | Run lifecycle wave | hook, promise, timer, abort | callback slots, receipt projection |
| run-engine-memory.ts | 47 | 8 | 1 | 8.0 | M* | Link memory | public memory | lazy detachment |
| local-observation.ts | 110 | 24 | 3 | 8.0 | C | Maintain local ring | observer, flush, record | queue ownership and retention |
| drive-managed-member.ts | 121 | 32 | 4 | 8.0 | T | Run managed worker | worker, publication, signal, result | run input and context selection |
| composition/embedding/planner-host.ts | 42 | 8 | 1 | 8.0 | C | Measure embedding input | UTF encoding | scratch buffer sizing |
| run-effect-capabilities.ts | 151 | 29 | 4 | 7.2 | ASPMT | Invoke run capability | hook, user input, timer, store | checkpoint state and fallback |
| composition/embedding/vector-projection.ts | 67 | 14 | 2 | 7.0 | C | Capture vector batch | adapter, typed buffers | index and vector projection |
| run-tool-around.ts | 135 | 24 | 4 | 6.0 | C | Drive around hook | interceptor, continuation, timer, abort | detached receipt handling |
| run-engine-history.ts | 59 | 12 | 2 | 6.0 | EM | Mirror history | live history, public snapshot | detachment and lazy linkage |
| agent/tool/single-dispatch.ts | 92 | 24 | 4 | 6.0 | C | Invoke prepared single tool | tool, timer, abort, result | dispatch eligibility and result admission |
| agent/tool/preparation-effects.ts | 67 | 18 | 3 | 6.0 | C | Prepare tool | parser, policy callback, error | failure classification |
| run-engine-tools.ts | 105 | 21 | 4 | 5.2 | APST | Execute tool | parse, callback, rendering, result | failure normalization |
| composition/embedding/observation-capability.ts | 68 | 15 | 3 | 5.0 | C | Observe embeddings | sink, clock, callback | local receipt projection |
| run-program-port.ts | 80 | 14 | 3 | 4.7 | P | Open child | callback, child, publication | child envelope and result |
| run-model-cursor.ts | 109 | 14 | 3 | 4.7 | ASPMT | Read model cursor | iterator, promise, abort | pull and close state |
| run-memory-store-effect.ts | 65 | 14 | 3 | 4.7 | C | Invoke memory store | store, abort, logger | receipt mapping |
| run-lifecycle-admission.ts | 58 | 14 | 3 | 4.7 | C | End lifecycle | hook, publication, promise | eligibility and session-end mapping |
| run-event-iterator.ts | 78 | 14 | 3 | 4.7 | S | Serve event iterator | iterator, promise, cancellation | reader completion |
| run-context-section.ts | 43 | 9 | 2 | 4.5 | C | Resolve context | callback, abort | context acceptance |
| run-usage-estimator.ts | 61 | 13 | 3 | 4.3 | C | Estimate usage | estimator, abort, timer | receipt validation |
| run-lead-synthesis.ts | 74 | 17 | 4 | 4.2 | T* | Join lead synthesis | cancel, wait, observer, lead | quiet loop and active joins |
| run-pipeline-timer.ts | 68 | 12 | 3 | 4.0 | C | Track tool deadline | timer, abort, promise | pause bookkeeping |
| run-team-board.ts | 55 | 11 | 3 | 3.7 | T* | Serve task board | hook, promise, result | mutation serialization and error class |
| run-team-progress.ts | 56 | 7 | 2 | 3.5 | T* | Publish progress | timer, observer | timer identity |
| run-team-member-effects.ts | 52 | 10 | 3 | 3.3 | T | Activate members | worker, signal, promise | pending and cancellation |
| run-hook-timing.ts | 55 | 10 | 3 | 3.3 | C | Time hooks | hook, timer, signal | deadline validation |
| run-tool-after.ts | 41 | 6 | 2 | 3.0 | C | Review tool | hook, callback | receipt mapping |
| run-tool-deadline.ts | 52 | 8 | 3 | 2.7 | C | Enforce tool deadline | timer, abort, join | wait state |
| run-model-transport.ts | 40 | 5 | 2 | 2.5 | ASPMT | Forward model stream | stream, clock | batch shape |
| platform-effects.ts | 47 | 4 | 2 | 2.0 | ASPMTE | Sample platform | clock, entropy | identifier formatting |
| observation.ts | 40 | 4 | 2 | 2.0 | C | Forward observations | clock, sink | runtime selection |
| http-effects.ts | 40 | 3 | 3 | 1.0 | C | Forward HTTP effects | fetch, headers, stream | transport adaptation |

## Selection

The highest session density comes from combining admission, model request preparation and release in one file. The conditional user reads constrain this work. In particular, a policy with a rejected getter must stop before the next group, and an adapter can observe the order of registry and hook access. Keep these captures in place. Move decisions into existing Rust receipts when the engine has the necessary facts. Start with summary limits and terminal reporting, then tackle session entry, team state and tool capability lifetime. The largest drivers include interleaved effects. Replacing the promise, abort and getter bodies with generated code would not change ownership.
