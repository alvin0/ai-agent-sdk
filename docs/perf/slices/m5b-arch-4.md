# Wrapped agent crossings and tool compatibility

Target the wrapped agent before further conversion. Inspect the binding traffic of tool policy, around and continuation callbacks. Reduce repeated host reads and transient callback bindings while preserving getter order, reentrancy and Promise boundaries. The goal is to return both backends to the workflow ceiling. Pending admission and dispatch changes remain separate until then.

## Reset control

The unified crossing probe used the archived int32y carrier and package to derive the ceilings. The resulting limits matched wire's file byte for byte. For the reset control the package and both carriers were rebuilt from the unchanged production sources. The following blocks are slice-report output. The control and partial probes use the base itself as head.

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

## Where the crossings occur

I repeated the wrapped workload with the same warmup and output checks but stopped counting just before entering the initial policy or around entry. This is a partial count, not a candidate result.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: f90066520dffe3c69defd17e6cfd591e5bbccf4e
Handwritten core TS: 8744 → 8744 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 0   Changed tests: 0
Crossings agent-wrapped: native 3037 / WASM 2671 (ceiling 3380 / 968)  OVER CEILING
```

I also restricted the counter to the dynamic extent of coreJsGlue dispatches for runEffects with operation publication. The native probe toggled the perf control FIFO and the WASM probe gated import counts. Both paused during nested instrumented binding calls, including the cached tool methods. Uninstrumented continuations can still contribute. The import total agrees with the independently instrumented binding stack. This partial count overlaps the prefix above. Do not sum them.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: f90066520dffe3c69defd17e6cfd591e5bbccf4e
Handwritten core TS: 8744 → 8744 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 0   Changed tests: 0
Crossings agent-wrapped: native 18309 / WASM 14517 (ceiling 3380 / 968)  OVER CEILING
```

The publication path alone exceeds the whole-operation budget. The ordinary agent also exceeds the wrapped budget without before or around hooks. In the source-mapped trace the dominant callers were run-effect-driver and run-effect-binding. The arch changes cannot remove publication calls in those owners.

## Proposed coordination

Have the effect owner keep pending publication metadata in the Rust run state across resumes. The existing engine receipt should carry only live host work. Keep empty publication transitions in Rust and avoid reading optional fields from JS for every step. Preserve the observed order of logger binding, detached callbacks, timers, stream completion and errors. Measure publication again before resuming tool conversion. The proposal needs the effect owner's review.

## Arch attempt

Bind the private around action and owner directly to cached continuations. Reuse the private before port for invocation state. Use named property operations for short-lived native callback frames to avoid loading key handles from the JS key array. Leave the public next wrappers intact. Keep schema error precedence, member diagnostics, lossless-clone short circuit and compaction cleanup fixes separate from the paused admission and dispatch conversion.

## Correctness build

The TS increase comes from explicit dot-form member expressions. The engine throws from a local object carrying the value already read, preserving the getter count. Source tests install the unminified helper on the selected runtime to pin receiver spellings. The distributed helper uses the bundler's identifiers. A definition lacking execute wins over a throwing schema walk. Compaction now prepares delivery before opening the stream and dispatches by an explicit Rust tag. A missing clone returns false before accessing the runtime.

The reset control and candidate use the same offline crossing probe and int32y limits. No workload grew. The report still exits with a ceiling failure. This is a correctness handoff under the performance stop, with no resumption of conversion.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8882 (+138)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2918 (+138)
Allowlist added: none   Allowlist removed: none
Changed files: 16   Changed tests: 2
Crossings tool-dispatch: native 750 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 847 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 33315 / WASM 27735 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7335 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10547 / WASM 9312 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6925 / WASM 6616 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 17104 / WASM 15409 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1288 / WASM 1189 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

Both full suites passed, along with shared outputs, pinned digests, getter trace comparisons to the reset control, edge and public API checks, type checks, generated declarations, Rust boundaries, formatting, workspace and wasm32 Clippy, targeted Rust tests and registry parity. Focused diagnostics passed on both backends after installing the source helper. A WASM embedding timeout passed on its isolated rerun. The full native suite was rerun with Git environment overrides cleared so the release fixture used its own temporary repository.
