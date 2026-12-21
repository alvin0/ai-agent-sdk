# Performance recovery, attempt 2: design note (approved 2026-12-21)

## Problem (profile, int33a vs int32y, interleaved A/B)

- Time: agent-3x4 ≈1.8×, team-3 ≈1.5–1.7×, program-4 ≈1.5–1.7× on both backends.
- Crossings: agent-3x4 is 10,655 native / 9,225 WASM against int32y's 910 / 484.
- Root cause: Direction B moved **per-step hot loops** (publication, effect dispatch, session drive, managed-team steps, tool callbacks) onto live-handle driving. Every event and step now re-reads JS state field by field.
  - agent-3x4 publication alone costs 2,976 WASM imports per op.
  - sessionFlow and managedFlow imports each exceed their ceilings on their own.
- Attempt 1 (wire: removed opener action encoding and callback reallocation) cut crossings by about 1% and did not move time. It missed because it optimized the edges of the loop, not the loop design.

## Mechanism (clearly different from attempt 1)

**Hot-path rule.** Any loop that runs once per event, step, turn or tool call must cost a **fixed, small number of crossings per iteration, independent of payload size.**

1. **Rust owns hot-loop state.** Step and reply classification, publication rows, the ledger and turn state stay in Rust structs from the engine transition. Nothing is re-read from JS each step.
2. **One packet per step.** Rust emits a single batched receipt per step, holding the publication rows plus the host actions that are really needed. A policy-free TS consumer in the generic host executor performs them mechanically. This is the int32y receipt shape, but the decisions stay in Rust.
3. **JS handles are retained once.** User and host objects that the loop touches are captured once per run or session at setup, which is cold and may still use live-handle driving. They are retained as handles and invoked directly.
4. **Live-handle driving (Direction B) stays for cold paths only:** setup, admission, error paths, and the user-callback boundary itself.
5. **D1 is unchanged.** Observable getter reads and their order happen at exactly the points where the parent made them, either at the user-callback boundary or at setup capture. Internal SDK objects are not user-observable, so they are not re-read. Cancellation, steering and the sync/async handoff points must be preserved.

## Ownership for this attempt

| Lane | Scope | Workloads |
|---|---|---|
| wire | The **joint** publication producer and consumer: run_effects/engine publication, turn, the runEffects dispatcher, and the TS consumer in the session publication path (`run-session-delivery.ts`, `run-session-receipts.ts`). Wire may edit those two runtime files for this attempt only; runtime must not touch them. | agent-3x4, program-4 |
| runtime | sessionFlow and managedFlow hot loops: per-run session state captured once, and per-member and per-step team reads batched. | team-3, team-12, reuse, the session part of agent-3x4 |
| arch | Tool callback per-call cost: one packet per tool call, with handles captured at registration. | agent-wrapped, tool-around, program-4 tool part |

## Acceptance

- Interleaved A/B (`p1-smoke.mjs --prior` against the int32y archive): ≤1.25× on agent-3x4, team-3 and program-4, on both backends.
- Crossings within the ceilings in crossing-ceilings.json (≤2× int32y).
- D1 digests, getter logs and the full suites must be unchanged.

If attempt 2 misses, the goal goes to **Needs redesign**, and the next step is a maintainer decision on whether to roll the hot loops back to the int32y receipt design.
