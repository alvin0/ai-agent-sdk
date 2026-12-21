# Runtime 4b — managed worker compatibility

Target the template redirect and caller-owned methods in run-worker-setup and run-managed-team. Delete the TypeScript template shortcut and registration continuations to reduce handwritten core code. Reuse the Rust setup operation that selects the source for each worker command, retains prepared agents through settlement, and publishes the result under the admission scope. Keep collaboration descriptors separate from team descriptors.

The regression test compares default admission with an explicit lead route selected using empty lead session options. A separate frozen override checks collaboration method identity. Direct replay against the archived runtime-3 candidate on native and WASM matched the default specialty request on drive facts, configured outcome, event order, system text, model messages and tool names after normalizing generated identifiers and initialization time. An initial local probe omitted the archive argument and was discarded.

## Crossing gate — corrective exception

The workflow base already exceeds the ceiling for team workloads. This corrective adds low-level calls on both team workloads while named entries and workload digests match. All non-team counts are unchanged. The implementation removes the separate template path and restores the Rust futures for setup, publication, registration, drive and waiting. Each continuation reads live handles and roots them across awaits. The cost scales with the number of workers.

A narrower fix that reinstalls the parent TypeScript orchestration would leave the ownership finding unresolved. The next design should share handles across a single Rust worker lifetime and batch receipt capture at the existing batch boundaries, without merging user callbacks, changing promise turns or moving decisions back into JS. Workloads that exceed the ceiling without creating workers also require work outside this lane. The reviewer explicitly authorized this bug fix under the performance stop. Further conversion stays paused.

### Unchanged integration control

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: f90066520dffe3c69defd17e6cfd591e5bbccf4e
Handwritten core TS: 8744 → 8744 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 0   Changed tests: 0
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 35322 / WASM 28047 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7400 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10742 / WASM 9312 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6925 / WASM 6616 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17104 / WASM 15409 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)

```

### Candidate

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8686 (-58)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2722 (-58)
Allowlist added: none   Allowlist removed: none
Changed files: 12   Changed tests: 2
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 35322 / WASM 28047 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7400 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10742 / WASM 9312 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7703 / WASM 7065 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 20321 / WASM 17388 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Verification

Formatting, strict workspace and WASM Clippy, Rust boundaries, generated sources, TypeScript and public API parity passed. Focused default, native and WASM suites passed. Both pinned carriers agreed on the shared fixture digest. Session, live getter and managed callback logs matched the workflow control. The full forced-native suite passed. The initial default process was interrupted before completion, and the complete rerun passed. Crossing counts came from wire’s unified probe on the built carriers.
