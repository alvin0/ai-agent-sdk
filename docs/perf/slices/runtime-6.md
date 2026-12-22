# Runtime 6

Planned scope on int33d, largest first: run-engine-session.ts (drive projections and schema assembly), session-bindings.ts (profile installation and receipt types), run-team-sessions.ts (admission and port lifetime).

Rust now builds the session profile, tracks replacements by options identity, selects schema groups in receipt order, and constructs lease facts and drive commands. JS snapshots callable handles before getters run. The profile test checks repeated runtime-limit reads and the thrown object's identity. The team queue keeps its JS promises and publication callbacks. Rust owns the active lease, admission checks, redirect receipts, disposal and release. The small run-engine.ts edit removes the obsolete opening receipt import. The internal TS structures describe only fields still consumed in TS.

Both strict Clippy checks, formatting, boundaries, TypeScript, workspace and CLI builds and the public API comparison passed. The comparison used an unchanged int33d archive built here with the same release settings as the candidate.

The integration base contains the earlier cold1 checkpoint. The first commit in this bundle applies the remaining accepted cold1 source and test delta. The separate slice comparison starts immediately after that prerequisite, so the peer conversion contributes no lines to this chunk. The wake error fix reads the member before formatting the error and constructs the event in one record. Other wake events omit the error field.

The team comparison uses the interleaved smoke runner with the team fixtures from the crossing probe. It retains the same per-operation output checks, warmup and alternating order. The stock smoke runner flags ratios above its older threshold. The decision here uses the reviewer's option B limits and microcase exception.

## Runtime changes after the accepted prerequisite

~~~
Base: 5b105f2b5ed67b1b3c57d078e8eb068813f249fe   Head: worktree
Handwritten core TS: 8709 → 8455 (-254)   Files deleted: 0   Files added: 0
Debt (secondary): 2782 → 2782 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 20   Changed tests: 1
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 19428 / WASM 16854 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8227 / WASM 7767 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7924 / WASM 7719 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19750 / WASM 17673 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1296 / WASM 1245 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
~~~

## Combined diff from int33d

~~~
Base: d553e1ba1946869fa7c49c9fa2239355a23d2e64   Head: worktree
Handwritten core TS: 8929 → 8455 (-474)   Files deleted: 0   Files added: 0
Debt (secondary): 2782 → 2782 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 26   Changed tests: 2
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 19428 / WASM 16854 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 5832 / WASM 4826 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 8227 / WASM 7767 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7924 / WASM 7719 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19750 / WASM 17673 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1296 / WASM 1245 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
~~~

Both team sizes passed the int33c guard on both backends. All stock workloads passed the option B timing guards with the stated microcase exception. The separate evidence directory contains raw interleaved samples for each control and the team-only runner. The over-ceiling workloads above remain warnings.

## Verification

The full forced-native and default suites passed. The focused WASM suite passed. A default worker startup timeout cleared on the isolated file rerun. The native image-retention stress test exceeded the runner timeout in the focused run and its retry, then passed in the full suite. No timeout settings or assertions changed.

The pinned fixtures, getter logs and generated checks passed on the combined build. The stock runtime proof matched digests but rejected the extra peer binding entries at team setup and the later model boundary. The evidence includes the unmodified failures and a separate probe that checks the exact expected session and peer entry deltas against int33d on both backends. It passed with the original digest, callback order, retained snapshot and rejected factory checks intact. No repository probe changed.
