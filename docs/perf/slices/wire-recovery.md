# Wire recovery, first attempt

**Blocked.** Every workload already over its crossing ceiling improved, but all remain over. The time target against int32y also fails on both carriers. No conversion should resume on the strength of this result.

[Profile and attribution](wire-perf-profile.md) · [machine-readable counts](wire-recovery-counts.json)

The opener now calls the selected private method on its original receiver. It no longer serializes an action and constructs a JS argument array for each port call. Short internal callbacks reuse the carrier entry, binding only the state. Wider calls still receive all arguments. Setup retains local handles, and catalog sizing skips the intermediate state when there is no byte cap, after observable tool-name reads.

## Generated slice report

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8744 (+0)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2780 (+0)
Allowlist added: none   Allowlist removed: none
Changed files: 18   Changed tests: 0
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 35139 / WASM 27864 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7169 / WASM 5528 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10655 / WASM 9225 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 6833 / WASM 6524 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 16805 / WASM 15110 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1265 / WASM 1166 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Interleaved comparison

Each run invoked `P1_AGENT_ROUNDS=7 node scripts/perf/p1-smoke.mjs --prior /tmp/w75/b1base` with a separate record file. The archive is int32y. A ratio above one means the checkout took longer. The final column is the median of the three paired ratios. All three invocations exited nonzero.

| Backend | Workload | A/B 1 | A/B 2 | A/B 3 | Median |
| --- | --- | ---: | ---: | ---: | ---: |
| native | agent-3x4 | 1.960× | 1.800× | 1.857× | 1.857× |
| native | team-3 | 1.711× | 1.455× | 1.804× | 1.711× |
| native | program-4 | 1.661× | 1.714× | 1.733× | 1.714× |
| native | tool-dispatch | 1.162× | 1.004× | 1.175× | 1.162× |
| native | history-128 | 0.986× | 0.991× | 0.992× | 0.991× |
| native | embedMany | 1.014× | 1.104× | 0.983× | 1.014× |
| wasm | agent-3x4 | 1.912× | 1.796× | 1.820× | 1.820× |
| wasm | team-3 | 1.336× | 1.472× | 1.494× | 1.472× |
| wasm | program-4 | 1.397× | 1.483× | 1.562× | 1.483× |
| wasm | tool-dispatch | 1.077× | 1.118× | 1.221× | 1.118× |
| wasm | history-128 | 1.016× | 1.115× | 0.963× | 1.016× |
| wasm | embedMany | 1.079× | 1.149× | 1.014× | 1.079× |

## Remaining cost

The entry counts stayed constant. Opening and setup savings do not address the repeated reads on every publication. Even if every import attributed to runEffects disappeared, unrelated session and tool calls would keep the current integration over budget. A further attempt needs a joint change to the publication producer and consumer. Carry the step and reply classification in Rust from the existing engine transition, retain JS handles on the run, and emit only calls needing actual host work. The session owner must preserve the existing synchronous and async handoff points, including cancellation and tool-round steering. A wire-only shortcut that assumes an ordinary array or skips observable getter reads would violate D1.

## Correctness verification

Both strict Clippy commands, formatting, boundaries, generated checks and type checking passed. Native and WASM passed the focused suites, abandoned-run retention checks, shared fixtures, pinned digests and getter log comparison. Public API parity, the full forced-native suite and the default suite passed. This verifies behavior only. The recovery target remains unmet.
