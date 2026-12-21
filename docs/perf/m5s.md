# M5-S session admission and lease audit

**Hold for review.** Against M5-R2b (`8d6cb975`), native team-3-factory exceeded +3% in both orders. The debt and binding-call goals passed. The paired performance gate did not.

## Ownership

The existing `admitSessionEntry` operation returns the open receipt on first entry. Rust resolves system sources with and without supplied instructions, catalog and schema bindings, team attachment and managed replacement, resource sharing, stream defaults, compaction, skills, diagnostics and trace sources. Team preflight admits the two option graphs directly without creating throwaway turn leases. A worker constructed outside standalone admission receives its profile during options capture. A restored session uses one open operation after the owner exists.

The invocation grant binds delivery, refresh, model override, strict input, memory binding, lifecycle tracking, cleanup and failure dispositions. Only Rust may issue a continuing empty-method grant. JS binds it to the successfully established session state, method and options identity. A changed options owner, nonempty input, active observer, active turn, invalid history or closed lease cannot use it. There is no comparison of serialized requests. Managed replacement installs the profile supplied at open. Rust still handles explicit snapshot, idle, injection and non-idle release requests separately. These are distinct operations outside ordinary turn admission.

The host retains callback and tool identities, binds supplied slot and skill names, maps Rust diagnostics to error constructors, connects signals, orders promise cleanup and exposes frozen public views. Session settlement and attachment helpers previously emitted into the generated facade now execute in the portable core. No new generated policies. Core ABI 923.

### Debt recount

`node scripts/measure-core-debt.mjs` reports 10,331 → 9,611 (−720). Removing the original 608 + 159 charged lines from the count is a reclassification after moving decisions, not 767 physical deletions. The two proposed shell entries now contain 645 + 184 code lines. The existing session bindings shell grew 38 → 150. Charged changes total +47 in run-engine (+31, including lease eligibility), run-worker-setup (+3) and run-catalog-capabilities (+13). The last file keeps dynamic program registry origin selection and mode fallback charged. No credit for generated deletions. History batch and image traversal remain charged.

## Calls and timing

Separate Node processes for native and WASM, with the M5-R2b control archived before rebuilding. The binding probe wraps exposed functions, constructors and writable prototype methods, warms each workload three times and alternates eight operations per side. These are JS binding calls, not individual N-API operations or WASM imports. Only `admitSessionEntry` changed. It fell 3 → 2 for each agent workload and 7 → 5 for each team workload on both backends. No sessionHost calls on those measured paths. The history, schema and program workloads had identical counts.

| Workload | Native calls/op | WASM calls/op |
|---|---:|---:|
| agent-3x4 | 51 → 50 | 53 → 52 |
| agent-stream-3x4 | 51 → 50 | 53 → 52 |
| agent-8x12 | 170 → 169 | 172 → 171 |
| history-128 | 1 → 1 | 1 → 1 |
| history-4096 | 1 → 1 | 1 → 1 |
| schema-16 | 0 → 0 | 0 → 0 |
| schema-768 | 0 → 0 | 0 → 0 |
| team-3 | 66 → 64 | 69 → 67 |
| team-3-factory | 66 → 64 | 69 → 67 |
| program-4 | 32 → 32 | 35 → 35 |
| team-12 | 138 → 136 | 141 → 139 |

First attempt maintained call counts but still built two unused team grants and required an established session for the first continuing grant. Native team-3 was +4.30% and +4.03% reversed. WASM agent-3x4 was +3.75% and +3.60% reversed. In a separate instrumented comparison, WASM entry calls for agent-3x4 cost 77 → 120 µs/op and team-3 cost 90 → 136. Attempt two fused preflight and issued continuing grants at qualifying opens. The remaining team cost has not been isolated. The profile and managed replacement still add serialization and materialization work even with fewer calls.

### Final paired run

Each group used `P1_AGENT_ROUNDS=24 node --expose-gc scripts/perf/p1-agent-ab.mts --host-pair <native|wasm> target/m5s/control <before|after>` in a granted quiet window. Three runs, starting before, after, before. Cells show median wall µs/op and median of 72 adjacent percentage differences. Digests matched the Arch16 file on every row.

| Workload | Native µs R2b → S | Paired Δ | WASM µs R2b → S | Paired Δ |
|---|---:|---:|---:|---:|
| agent-3x4 | 3500.28 → 3418.11 | -2.46% | 3728.08 → 3694.35 | +0.81% |
| agent-stream-3x4 | 4288.21 → 4307.00 | +1.03% | 4490.27 → 4607.94 | +1.59% |
| agent-8x12 | 11588.39 → 11389.36 | -0.99% | 10036.01 → 9990.00 | +1.02% |
| history-128 | 5.28 → 5.61 | +1.48% | 5.68 → 6.03 | +1.76% |
| history-4096 | 182.45 → 151.83 | -13.81% | 120.19 → 120.38 | +0.81% |
| schema-16 | 18.12 → 18.19 | -0.01% | 18.18 → 18.17 | -0.02% |
| schema-768 | 301.28 → 301.42 | +0.07% | 298.54 → 298.67 | +0.01% |
| team-3 | 3099.80 → 3156.13 | +2.73% | 3577.57 → 3731.80 | +3.08% |
| team-3-factory | 3077.83 → 3158.19 | +3.41% | 3113.34 → 3066.17 | +1.17% |
| program-4 | 1772.25 → 1782.87 | -0.25% | 2136.35 → 2174.51 | +1.69% |
| team-12 | 5034.63 → 5392.54 | +2.91% | 4757.96 → 4849.48 | +1.86% |

### Team repeat

Same artifacts, after, before, after, appending `team-3 team-3-factory team-12` to the command. Native team-3 also crossed the threshold on the repeat. WASM team-3 fell just below it. No third implementation.

| Workload | Native µs R2b → S | Paired Δ | WASM µs R2b → S | Paired Δ |
|---|---:|---:|---:|---:|
| team-3 | 3237.59 → 3360.53 | +3.04% | 3709.08 → 3862.15 | +2.92% |
| team-3-factory | 3162.74 → 3246.11 | +3.64% | 3277.48 → 3203.96 | +2.30% |
| team-12 | 5150.67 → 5252.86 | +1.82% | 5046.62 → 5051.91 | +1.10% |

## Verification

- Core native and core WASM release builds, workspace and CLI builds, TypeScript, Rust boundaries and formatting passed. Workspace and wasm32 Clippy passed with warnings denied. Core, native and WASM crate tests passed (577 passed, one ignored). Generated checks matched 1,095 modules. Public API parity passed across 32 packages.
- The focused set covered 104 files. Native had 539 passes and two skips. WASM had 538 passes, two skips and a 5-second timeout in history restoration during an extended pause. All 34 tests in history.spec.ts passed unchanged on isolated WASM rerun. The two getter and admission files passed again after tightening their assertions (11 tests per backend). All shared fixtures ran via the forced distributions, including runtime contracts, skill activation, topology, context optimization, overflow, logic review and run-engine evidence. Full suites deferred to the batch gate.
- D1 changes in run-admission-plans.spec.ts replace two internal generated short-circuit helpers with profile admission and options replacement checks. agent-session-js-glue-parity.spec.ts records exact registry, nested limits, compaction, event buffer, maxTokens and signal getter order and count, checks distinct owners, and exercises busy rejection, method change and reset. run-engine-steps.spec.ts passes a typed settlement into the cleanup test. No user objects are traversed through new Rust getter callbacks.
- The recorded mixed history fixture matched byte-for-byte on TypeScript, native and WASM. All four 10k hashes from scripts/perf/m3-history-bytes.mjs also matched, including ordered entries 9d606bc4d92f3dd6028e07b4c51b66acd274c26b13c934c8540f6912420139bd.
