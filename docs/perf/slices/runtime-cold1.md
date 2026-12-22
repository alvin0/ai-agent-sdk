# Runtime cold admission and cleanup

## Scope selected before editing

- Start with `run-worker-setup.ts`, the largest dedicated setup file in the runtime lane. Target guard inheritance on configured leads and the worker setup failure and cleanup path. Keep setup facts live until the original read point.
- Inspect `run-managed-team.ts` next for construction-only host connections. Do not change its drive, wait, publication or event consumers.
- Leave the larger mixed `session-bindings.ts` alone because it includes shared session and per-run bindings. Keep the lease and engine paths out of this slice.

Use int33c as both the crossing reference and the interleaved control.

## Changes

Worker setup now sends overlay facts directly to the Rust worker policy. Rust reads failed setup evidence after the abort and deadline checks, then applies the existing cleanup and error precedence. The ready receipt still bypasses failure planning. The host keeps native spread, array methods, and hook enumeration. Rust compares live interceptors and approvals before asking for the shared hook map. A throwing getter skips that final map.

The construction changes use ordered slot reads for memory and message board, and static handles during initialization. The team and session drive loops are unchanged. The unneeded TypeScript description of the overlay receipt was removed along with the forwarding code. No allowlist changes.

## Control

I built int33c and the candidate with the same release settings. The unified probe reproduced the committed int33c counts exactly on the control archive. Both strict Clippy invocations, formatter and boundary checks passed.

## Gate result — blocked pending redesign

The focused default, native and WASM tests passed, as did the complete forced-native and default suites, workspace and CLI builds, type checking, generated output check and public API comparison. Session, live and managed getter logs match on both backends.

The shared fixture and workload digests matched. The stock runtime-proof interval equality assertion failed on both backends. It expects an agentPolicy entry during worker setup between the overlay and the model. A diagnostic rerun compared every interval including sessionFlow and managedFlow, expecting precisely the removed overlay call in that interval. It passed on both backends, including the subsequent late rejection checks. The repository probe was left unchanged.

The unified probe showed no growth in named or low-level calls relative to int33c. WASM team calls fell and all other low-level totals matched. The report below also shows the inherited int32y ceiling flags. The cold gate compares against int33c.

The interleaved smoke gate failed on WASM history-128. The longer repeat on unchanged binaries failed on native history-128. All other workloads passed both times. Neither run qualifies. See the adjacent runtime cold smoke design note for the diagnostic control and proposed change. Raw results accompany the blocked bundle.

## Slice report

```
Base: efad681ca8fc2356f91ba3c112ab38911b83eb1f   Head: worktree
Handwritten core TS: 8929 → 8899 (-30)   Files deleted: 0   Files added: 0
Debt (secondary): 2789 → 2759 (-30)
Allowlist added: none   Allowlist removed: none
Changed files: 10   Changed tests: 2
Crossings tool-dispatch: native 751 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 18635 / WASM 15993 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5852 / WASM 4834 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 7346 / WASM 6870 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6785 / WASM 6276 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17261 / WASM 14763 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1072 / WASM 999 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```
