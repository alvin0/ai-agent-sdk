# Migration status

Updated at each integration. Rules: [WORKFLOW.md](WORKFLOW.md). Log: [progress.md](progress.md).

## Current base

| | |
|---|---|
| Last committed integration | int48 `0e4b23c0` (int33b; gate int48 green, committed 2026-12-21) |
| Gated, awaiting commit approval | int33d (gate int49 green, smoke 1.2–1.65× int32y) and int33e `dd2e71d9` = int33d + arch-5 + runtime-6; ABI 965; gate int50 green; smoke 1.17–1.79× int32y and 0.81–1.15× int33d |
| In review / rework | arch-6 `e79635c2` (−268; diagnostics fix arch-6b pending), wire-5+6 `b115fa32` (bindings: 4 D1 defects, rework wire-6b), runtime-7 (worker admission redesign approved) |
| Handwritten core TS (primary) | **8,202** at int33e (int33d: 8,929; int48: 8,686; int32y: 11,976). Every chunk must be net ≥ −250. |
| Debt (secondary) | 2,677 (int33e) |
| Core ABI | 965 (int33e) |

## Performance stop (2026-12-21)

Interleaved A/B, int32y vs int33a, same load:

| Workload | Native | WASM |
|---|---|---|
| agent-3x4 | 15.0 → 26.7 ms (1.78×) | 1.77× |
| team-3 | 10.7 → 22.0 ms (2.06×) | 1.64× |
| program-4 | 8.4 → 14.0 ms (1.67×) | 1.87× |
| tool-dispatch | 1.05× | 1.15× |
| embedMany | 1.00× | 0.75× |

Crossings are 6–20× int32y. Conversion on these paths is paused; all lanes are doing performance recovery to reach ≤1.25× int32y and the crossing ceilings.

## Decision 2026-12-21: option B

- Crossing ceilings are warnings until conversion completes.
- Blocking limits: p1-smoke ≤2.0× int32y on every workload and backend, and ≤1.15× against the previous integration.
- Combined int33c measured 1.2–1.6×; int33c is the next candidate.
- Conversion is resumed on all paths.

## Crossing ceilings

Ceiling = 2× the int32y count, in [crossing-ceilings.json](crossing-ceilings.json) once the unified probe lands (wire lane). Known overruns to fix before more conversion in their area:

- wrapped agent: native +178%, WASM +422% vs int32y (arch).
- team-12: native 5,969 after the runtime-4 cuts (runtime). Recheck against the baseline.

## Open defects (int33d)

| Defect | Owner | Plan |
|---|---|---|
| WASM primordials are captured lazily (Reflect object) or read live (Reflect.apply, JSON via glue). A patched global splits native and WASM. | wire | Root fix: capture eagerly at WASM init (in progress) |
| record_static uses set semantics (native single field, WASM Reflect.set) instead of define | wire | Root fix in progress |
| WASM is_instance has no OrdinaryHasInstance fallback | wire | In progress |

## Open defects (older)

| Defect | Owner | Status |
|---|---|---|
| Template fast path / caller-owned instructionsFor | runtime | **Fixed** in runtime-4b (reviewed) |
| Orchestration moved into TS (run-managed-team.ts:79-121, run-worker-setup.ts:130-142) | runtime | runtime-5 |
| Member-error labels: arch-4 key table renames every same-named call site; must use per-call-site labels | arch | arch-4b (arch-4 rejected) |
| Schema-walk vs invalid-definition precedence: settle empirically against the int32y archive | arch | arch-4b |
| Native read_slots nullish message; planner invoke; live/captured Object/Array split | wire | wire-4 |
| run-turn-input / run-turn-port decisions still in TS | wire | wire-4 |

## Lanes and file ownership

| Lane | Working on | Owns (charged files) |
|---|---|---|
| arch | arch-4 | run-engine-compaction, history-batch, history-freeze, history-host, initial-history, history-images, tool-admission, run-engine-tools, single-dispatch, run-tool-batch, tool-definition-checks, run-program-question, run-tool-after, single-selection, argument-input, schema-snapshot, output-schema(-facts), execution, tool-runtime, preparation-effects, json-check, mcp, member-error; **shared binding trait owner** |
| wire | wire-4 + unified crossing probe | run-engine-history(-packet), run-history-handle, run-entropy, platform-effects, run-catalog-capabilities, run-hook-timing, abort-race, run-stream-errors, accounting/error, run-engine-observer, marker-text, item-cursor, run-descriptor, token-estimator-host, repetition, program-config, run-spill-reader, model-error, unsupported-error, run-turn-input, run-turn-port |
| runtime | runtime-4b, then runtime-5 | run-worker-setup, run-managed-team, run-session-lease, run-engine, run-team-catalog, run-session-call-config, run-skill-discovery, rust-model-tools-host, composed, managed-task-host, session-receiver, run-memory-handle, public-message, delivery/ack, run-delivery-policy, integration |

## Needs redesign (stop-loss reached; reopen only with an approved design note)

- Provider/adapter setup speed (M2 / M2R-1): four attempts.
- program-4 setup cost: repeated attempts without reaching the class target.
