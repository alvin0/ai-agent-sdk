# Runtime recovery attempt 2 · Needs redesign

Blocked. The runtime branch misses both the crossing and elapsed-time gates. No integration marker. The maintainer decision is whether to restore the int32y receipt boundary for the hot loops. I recommend restoring it while keeping the per-member specialty selection, setup cleanup and caller-owned function fixes from runtime-4b. No third attempt on this design.

## Scope

The [profile](runtime-perf-profile.md) measured the verified runtime-4b parent. The interrupted attempt-1 key-cache WIP is excluded. This is a runtime-only experiment on a1a7f798. Wire publication and arch tool changes are absent. This measurement cannot establish the performance of the integrated lanes.

The session uses the Rust profile's ordered schema sections, runtime insertion boundary, model groups and program groups. The host projects the entire catalog in a single call, snapshots indexed handles before schema getters and builds the run command from the retained frame. Rust selects optional span, tracing and lifecycle work. The managed flow keeps setup and drive handles for the team, sends ready, cancel, notification and wait batches, and uses the host’s promise membership result to decide in Rust whether to repeat the wait. The per-member setup command still selects the source on every admission.

The batched projections and groups have fixed crossing costs. Other work still scales with member count. Each independently admitted member still registers a callback, starts a setup and drive, and waits on a distinct completion. Async continuation work is partly outside named entries. Per-run assembly still crosses the binding for options, callbacks and setup. The host consumer also increased handwritten TS. No exemption was requested.

## Slice report

`node scripts/perf/slice-report.mjs --base f90066520dffe3c69defd17e6cfd591e5bbccf4e --counts docs/perf/slices/runtime-perf2-counts.json` with the wire probe ceilings. This base includes the changes from runtime-4b in the reported delta. See the [runtime-4b report](runtime-4b.md) for the immediate control.

```text
Base: f90066520dffe3c69defd17e6cfd591e5bbccf4e   Head: worktree
Handwritten core TS: 8744 → 8781 (+37)   Files deleted: 0   Files added: 0
Debt (secondary): 2780 → 2767 (-13)
Allowlist added: none   Allowlist removed: none
Changed files: 18   Changed tests: 2
Crossings tool-dispatch: native 768 / WASM 556 (ceiling 1472 / 1002)
Crossings tool-around: native 867 / WASM 639 (ceiling 1572 / 1084)
Crossings agent-wrapped: native 35205 / WASM 27882 (ceiling 3380 / 968)  OVER CEILING
Crossings program-4: native 7400 / WASM 5764 (ceiling 2912 / 1656)  OVER CEILING
Crossings agent-3x4: native 10625 / WASM 9147 (ceiling 1820 / 968)  OVER CEILING
Crossings team-3: native 7512 / WASM 6834 (ceiling 1814 / 836)  OVER CEILING
Crossings team-12: native 19617 / WASM 16572 (ceiling 2894 / 890)  OVER CEILING
Crossings reuse: native 1254 / WASM 1139 (ceiling 82 / 6)  OVER CEILING
Crossings embedMany: native 4319 / WASM 4185 (ceiling 7686 / 6588)
```

## Probe detail

The [unified probe output](runtime-perf2-counts.json) includes named entries. WASM imports below are exclusive to the innermost active entry. A dash means no entry was recorded.

| Workload | Native entries | WASM entries | Session imports | Managed imports | Publication imports | Outside named entries |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 148 | 150 | 1015 | — | 2976 | 2152 |
| program-4 | 97 | 98 | — | — | 1799 | 819 |
| team-3 | 135 | 138 | 1067 | 1726 | 756 | 1482 |
| team-12 | 324 | 327 | 1940 | 3571 | 2457 | 4065 |
| reuse | 15 | 15 | 224 | — | 189 | 411 |

Session and managed imports together still exceed the entire WASM team budget before any publication is counted. The publication entry alone also exceeds the WASM agent and program budgets. Reducing either lane in isolation cannot close this gap.

## Interleaved smoke

Wire's p1-smoke runner loaded /tmp/w75/b1base and the built candidate archive in the same process per backend. Only the import and archive paths were adapted. Each repeat used seven alternating AB/BA rounds after warmup with offline fixture checks. Cells show separate prior → candidate medians in milliseconds per operation and the median paired ratio from the [recorded samples](runtime-perf2-smoke.json).

| Backend | Workload | Repeat 1 | Repeat 2 | Repeat 3 |
|---|---|---:|---:|---:|
| native | agent-3x4 | 8.634 → 18.196 (2.224×) | 10.013 → 17.731 (1.827×) | 8.165 → 15.328 (1.927×) |
| native | team-3 | 6.980 → 12.496 (1.806×) | 6.973 → 13.182 (1.833×) | 6.913 → 12.722 (1.876×) |
| native | program-4 | 5.159 → 9.956 (1.916×) | 5.969 → 9.367 (1.712×) | 5.492 → 10.175 (1.781×) |
| wasm | agent-3x4 | 10.133 → 19.520 (1.802×) | 9.889 → 20.916 (2.038×) | 11.342 → 22.204 (1.917×) |
| wasm | team-3 | 7.881 → 14.066 (1.614×) | 8.892 → 15.718 (1.720×) | 7.706 → 15.882 (1.735×) |
| wasm | program-4 | 6.270 → 9.578 (1.517×) | 6.287 → 10.825 (1.722×) | 6.294 → 9.842 (1.556×) |

## Compatibility

Formatting, both strict Clippy commands, Rust boundaries, TypeScript, generated types, workspace and CLI builds, API parity, focused default, forced native and forced WASM checks passed. Session, live and managed getter traces matched the verified parent on both backends. Both runtime proof runs passed with shared digest `d3ad55bdefa27ff913cd3c7333ea279f7a7e2ec4eb332c0fc93d1a4749ead32b`. The surface test now exercises the production receipt consumer, including a throwing getter and an explicit packet count.

The full forced-native and default suites both passed with 8,060 tests passed and four skipped each. The initial native launch inherited the private Git environment, affecting a release-plan fixture. Clearing the overrides isolated the fixture and the complete native run passed. The default run timed out in image retention and embedding observation. The single full rerun with VITEST_MAX_WORKERS=1 passed with unchanged timeouts. No test-only Git commits are included in this bundle.
