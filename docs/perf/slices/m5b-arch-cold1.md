# Arch cold setup — tool definition admission

## Selection before implementation

I reviewed the largest definition and registration files first. The public tool definition file mainly declares types. Tool registry registration already delegates to Rust, and the registry also serves live dispatch. The lifecycle registry is generated. I excluded those files and the per-call packet.

The handwritten setup targets in descending size are `internal/rust-host/tool-admission.ts`, `internal/rust-host/tool-definition-checks.ts` and `agent/tool/schema-snapshot.ts`. The goal is to combine the existing schema and scalar admissions, keeping the observable descriptor order, callback receivers, output marking and error precedence. Program setup uses this path.

## Correctness carry-forward

The arch-4c fixes were replayed over int33c before converting admission. The old worker template module was deleted on this base. The replacement worker factory already invokes the signal directly in JavaScript.
## Member audit

I compared the removed member expressions in `git diff 223ad99f..HEAD -- packages/core/src` with the Rust additions, including the method lookups split from their argument lists. The list below covers the user-facing sites that require source spelling. Line references point into the int32y TypeScript. The generic path has no property-name classification. A native invocation that returns a status error for a non-function now lets the engine raise the Reflect.apply error, as on WASM. A thrown callback exception passes through unchanged.

| Parent | Expression | Rust site |
| --- | --- | --- |
| run-engine-effects.ts 118 | callback.call | engine/program submit_checkpoint, before freezing the event |
| run-engine-effects.ts 230 | direct?.captureRequestCatalog | engine/catalog capture |
| run-engine-model.ts 157, 170 | registry.stream, adapter.stream | engine/dispatch registry_stream and direct_stream |
| run-engine-memory.ts 24, 36, 41, 50, 56, 61 | detached.snapshot, remember, forget, captureOriginalObjective, rewriteCapturedObjective, render | engine/memory detached branches |
| run-effect-ports.ts 55 | tool.tool.parse | engine/ports |
| run-lifecycle-admission.ts 35, 42 | endLifecycle.call, finishLifecycle.call | engine/termination |
| run-engine-session.ts 582 | prepareToolSources.call | session/flow/callbacks tool_sources |
| run-team-catalog.ts 71, 77, 80–81, 85, 87, 104 | application(...)?.get and has, source?.names and schemas, app?.has, app.executionMode, application?.experimentalForRequest | session/flow/catalog |
| run-managed-team.ts 292, 295–296, 427–428 | send.call, signal?.throwIfAborted, closed.signal.throwIfAborted, signal.addEventListener and removeEventListener | session/managed mail, signal checks and lifetime |
| run-lead-synthesis.ts 55, 67, 138 | signal?.throwIfAborted | session/flow/join |
| run-worker-setup.ts 170 | signal.throwIfAborted | session/managed/setup and template |
| program-handles.ts 55 and tool-hook-callback.ts 26 | parse.call | tool_flow authority and detached before replacement |
| tool-execution-result.ts 15 | classify.call | tool_flow/body |
| tool-capture.ts 10 | method.bind | tool_flow capture |
| tool-arguments.ts 25, 48 | JSON.parse, tool.meta | run-engine-tools live decoder and tool_flow/prepare |
| run-tool-policy.ts 160 | bound(...).call | tool_flow/approval denied |

The existing arch-4b labels still cover the before, around, after, broker, permission and approval callbacks, single selection, rewrite and classification, tool parsing, raw argument trimming, catalog lookup, image retention and observation capture. The tool execute, render and successful metadata calls still use JS member syntax. Explicit Reflect.apply calls have no dot-form receiver to reconstruct. Private binding operations, SDK-owned maps and arrays, Promise plumbing and internal packet codecs use the generic path. The removed JSON.parse shadow is no longer needed because the argument decoder executes the real global member call.

## Schema limits

The caller supplies the walk cutoffs. The fixed schema bounds independently determine which size violation wins in receipt order. A stricter caller cutoff with no fixed violation produces the parent's invalid-facts error. A proxy test checks that a looser item limit visits the extra descriptor before rejection.

### Additional error sites

The snapshot lease in managed wait uses `wait?.signal?.throwIfAborted`. The team instructions branch uses `team.team.instructionsFor`. The managed surface uses `surface.sendMessage`, `surface.markPending` and `surface.cancel`. Turn catalog lookup uses `source?.get`. Only the failure diagnostics change for these calls.

## Cold admission

The host records the same ordered descriptor tags in a single exact integer. Rust unpacks them into the existing schema validator and processes the optional output schema and scalar limits before asking the host to freeze the admitted definition. This removes the separate scalar binding invocation and the intermediate verdict objects. The host retains callback binding, object key order and the observable weak-set operations.

The control archive came from the shared int33c baseline build after the local baseline build was interrupted. Its named and low-level counts matched the checked-in int33c counts exactly. The reports below distinguish the cost of carrying forward the source diagnostics from the setup conversion itself.

## Packet follow-up

The indexed launch now uses the same Rust `self.index` lookup as the instrumented launch. The packet receives the resolved definition. The parity test initializes the binding, replaces the global Reflect object and observes the catalog lookup on a second issue. Untimed around posts again read `timed.get(row.slot)` before posting to the mailbox. This restores the observable Map call in JavaScript without adding a binding crossing.

Int33c invokes around hooks directly in its JavaScript packet. The shipped test therefore runs a real agent with a non-callable around hook. It still checks the shipped member helper for tool.parse and catalog.get. Earlier runs using the obsolete hook shim and the pre-review lookup are superseded by the checks on this packet.

## Measurements

The first two reports isolate the rebase and error labels, then the setup-only conversion before the packet review. The combined report includes the lookup restoration. The diagnostics required more handwritten code than the setup conversion removed. The agent-3x4 increase follows the restored indexed catalog lookup. The warning rows cover agent-wrapped, program-4, agent-3x4, both team sizes and reuse.

```text
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: 980f1d7c
Handwritten core TS: 8929 → 8993 (+64)   Files deleted: 0   Files added: 0
Debt (secondary): 2789 → 2853 (+64)
Allowlist added: none   Allowlist removed: none
Changed files: 31   Changed tests: 3
```

```text
Base: 980f1d7c   Head: HEAD
Handwritten core TS: 8993 → 8974 (-19)   Files deleted: 0   Files added: 0
Debt (secondary): 2853 → 2834 (-19)
Allowlist added: none   Allowlist removed: none
Changed files: 8   Changed tests: 2
```

```text
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: worktree
Handwritten core TS: 8929 → 8976 (+47)   Files deleted: 0   Files added: 0
Debt (secondary): 2789 → 2834 (+45)
Allowlist added: none   Allowlist removed: none
Changed files: 41   Changed tests: 5
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18608 / WASM 15969 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7407 / WASM 6882 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6785 / WASM 6277 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17261 / WASM 14764 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 999 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Paired smoke

The harness labels ratios above its legacy threshold as REGRESSION. Under option B all int32y comparisons pass. The first int33c run exceeded the gate on WASM history projection. The longer repeat is run separately after the suites, with the same binaries and interleaving.

### int32y

```text
native agent-3x4 6.2994 → 11.1307 ms/op 1.814x REGRESSION
native team-3 6.0958 → 10.5129 ms/op 1.786x REGRESSION
native program-4 4.3202 → 7.1988 ms/op 1.661x REGRESSION
native tool-dispatch 0.4055 → 0.4702 ms/op 1.135x
native history-128 0.0117 → 0.0148 ms/op 1.223x
native embedMany 4.2863 → 4.4463 ms/op 1.043x
wasm agent-3x4 7.8119 → 12.9871 ms/op 1.644x REGRESSION
wasm team-3 6.8212 → 10.4342 ms/op 1.573x REGRESSION
wasm program-4 4.9983 → 6.9532 ms/op 1.406x
wasm tool-dispatch 0.2674 → 0.2900 ms/op 1.022x
wasm history-128 0.0151 → 0.0149 ms/op 1.188x
wasm embedMany 5.0224 → 5.0130 ms/op 1.009x
```

### int33c initial

```text
native agent-3x4 11.1564 → 11.1991 ms/op 1.001x
native team-3 10.5916 → 10.6223 ms/op 1.000x
native program-4 7.2680 → 7.2331 ms/op 0.999x
native tool-dispatch 0.4445 → 0.4559 ms/op 0.972x
native history-128 0.0156 → 0.0166 ms/op 1.124x
native embedMany 4.3567 → 4.4775 ms/op 1.032x
wasm agent-3x4 12.5149 → 12.4082 ms/op 0.981x
wasm team-3 10.3043 → 10.5084 ms/op 1.007x
wasm program-4 6.8611 → 6.6397 ms/op 0.984x
wasm tool-dispatch 0.2650 → 0.2766 ms/op 1.018x
wasm history-128 0.0161 → 0.0171 ms/op 1.166x
wasm embedMany 4.6202 → 4.6643 ms/op 1.009x
```

### int33c extended

```text
native agent-3x4 14.1859 → 13.7112 ms/op 0.983x
native team-3 13.0000 → 12.6437 ms/op 0.989x
native program-4 8.8011 → 8.8278 ms/op 1.009x
native tool-dispatch 0.4308 → 0.4364 ms/op 1.007x
native history-128 0.0148 → 0.0119 ms/op 0.847x
native embedMany 4.5245 → 4.6252 ms/op 1.005x
wasm agent-3x4 13.2206 → 13.3767 ms/op 1.022x
wasm team-3 10.8751 → 10.5153 ms/op 0.993x
wasm program-4 7.6939 → 7.7343 ms/op 1.007x
wasm tool-dispatch 0.3129 → 0.3312 ms/op 0.997x
wasm history-128 0.0144 → 0.0153 ms/op 1.116x
wasm embedMany 4.8821 → 4.8732 ms/op 0.995x
```

The extended comparison passed on every workload and backend. The first history measurement did not reproduce at the longer sampling length. Both runs are retained.

## Checks

The full native and default suites, focused suites on both carriers, fixture digests, reference getter and public-read comparisons, TypeScript, generated files, API and edge checks, Rust boundaries, formatting, workspace and WASM Clippy, targeted Rust tests and registry parity passed.
