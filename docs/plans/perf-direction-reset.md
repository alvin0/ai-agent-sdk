# Direction reset: decisions in Rust, one capture per entry

Maintainer decision, 2026-12-18. This plan replaces the "Remaining work" list in [docs/perf/WORKFLOW.md](../perf/WORKFLOW.md) and takes priority over any slice now queued. Everything in WORKFLOW.md that this plan does not change stays in force: roles, worktree isolation, Changes → Staged flow, honesty rules, provider and model policy, security rules, and no commits.

## Why the direction changes

- Arch13 and Arch14 targeted −1,000 and −600 hand-written TS lines and delivered −19 and −5. Arch15 added +3. Runtime lanes C1–C8 put almost nothing into production. Most recent slices only proved "not more than 3% slower".
- Arch10–12 showed that a fine-grained JS↔Rust exchange costs more than the logic it moves (+12% to +22% on compaction). Batch 34 attributes about 13.8 ms of the 17.5 ms P23 native gap to the binding, the host API and glue, not to Rust compute.
- The root cause is the compatibility contract. Rust must reproduce the exact getter and proxy read order of TS 65bdc1d on user-supplied objects. That rule rules out bulk reads. Each slice therefore has to either cross the boundary per field, which costs speed, or leave the reads in JS, which costs Rust share. While that rule stands, the >99% Rust goal and the ≥3× speed goal block each other.

## Decisions (binding)

### D1. Compatibility contract

**Still required:**
- Byte-equal outputs, events, errors, messages and model requests against TS on every workload.
- The public types, error classes and package surface.
- The order, count and arguments of calls to user callbacks: `adapter.stream`, `tool.execute`, hooks, memory stores, `fetch`. User functions are never called earlier, more often or less often than today.

**No longer required:**
- The read order and read count of properties on user-supplied plain objects: options, definitions, schemas, configs.
- Re-reading a getter to observe a changed value.
- Stopping validation at the exact getter where TS stopped.

**New rule.** Every public entry point (agent/session creation, run, program, managed team, tool definition, adapter construction, memory and board options) captures its user options **once, at entry**, into plain data. That capture crosses into Rust as one typed snapshot. Rust validates and decides everything from the snapshot. Later changes to the user's object are not observed.

**Consequences:**
- `scripts/perf/p1-public-getters.mts` and the ordered getter and dispatch replay become informational. They are no longer gates.
- Update tests that pin read order to assert the snapshot semantics instead. List every such test in the slice report. Do not delete them silently.
- Add a changelog entry: "Options are read once when an API is called. Getters and proxies on option objects are no longer re-read."

### D2. Ownership metric: every decision in Rust

- The target "100% of SDK decisions in Rust" replaces the target ">99% of lines in Rust". `node scripts/measure-rust-share.mjs` is still reported but is no longer a target.
- **JS host shell.** An explicit allowlist of TS modules may contain only the following:
  - capturing user input into a snapshot, with no defaults and no validation decisions;
  - calling user callbacks and `fetch` and returning their results or exceptions;
  - promise, stream, AbortSignal and lifetime plumbing;
  - constructing public objects from Rust-produced data;
  - binding loading and backend selection.
- Extend `scripts/check-rust-boundaries.mjs` with this allowlist. Report hand-written core TS **outside** the allowlist as migration debt. That debt number is the ownership metric from now on.
- A host-shell module that contains a branch on SDK policy counts as a defect. Policy includes defaults, limits, admission, retry, ordering, error classification and so on.

### D3. Performance targets by workload class

| Class | Workloads | Native | WASM |
|---|---|---|---|
| Steady state, many turns or high throughput | agent-3x4, agent-8x12, agent-stream, team-3, team-12, team-3-factory, tool loop, history replay, concurrent agents | ≥3× TS | ≥1× TS, report ratio |
| Single short operation | program-4, compaction, history append (single and batched), schema | ≥1.5× TS | ≥1× TS |
| Setup and cold path | adapter construction (P23, P41, P4), registry, define, first session, cold start | ≤1.0× TS time | ≤2.0× TS time |
| Memory | 20 MiB SSE, 1,000 held sessions, 1-hour soak | peak RSS ≤1.5× TS | linear memory ≤4× stream size, flat in soak |

- A workload outside its class target is a defect with an owner milestone below. It is never reported as "within noise".
- On unchanged workloads, the paired non-regression gate (+3%, three runs of 24 adjacent pairs) still applies.

### D4. Process: declare the gain up front and stop the loss

- Before coding, every slice states:
  - the workload or metric it targets;
  - the expected gain (≥10% time, or a named crossing reduction, or ≥300 lines of debt removed);
  - the mechanism.
- If two implementation attempts of a slice miss the declared gain, stop. Record the result in progress.md and move on. Do not open a third variant.
- Slices whose only outcome is "no regression" are not allowed. Neither are designs that exchange per field or per register with the host (the Arch10–12 style).
- Build cost: build only the carriers a slice touches. Run the full suites once per batch, not once per slice (see `docs/perf/WORKFLOW.md`).

## Milestones (in order)

### M0. Baseline and documentation (no production code)

1. Update `docs/perf/WORKFLOW.md`:
   - goal and acceptance from D1–D4;
   - remove getter replay from the gate list;
   - replace "Remaining work" with a link to this plan.
2. Produce `docs/perf/baseline-reset.md`. It contains a single table of every workload in the D3 table, TS vs native vs WASM, at the current integrated HEAD. Use the existing runners (`p1-agent-ab.mts`, `p2-wire-ab.mts`, `p3-boundary-ab.mts`, `arch17-setup.mjs`, `scripts/perf/arch16/`). Next to each timing, give:
   - N-API calls or WASM imports per operation;
   - peak memory where it applies.

   This table is the "before" for every later milestone. It supersedes the pending Arch16 provider paired baseline.
3. Draft the host-shell allowlist (D2) and the current debt number. No code moves in M0.

### M1. One capture per entry for agent, session, program and team

- Add one typed snapshot capture per public entry. Rust consumes the snapshot and owns admission and validation. That includes:
  - grant admission;
  - mode observations;
  - worker policy and role;
  - tool definition and schema admission;
  - compaction and request limits.
- Delete the duplicated ordered-read and validation code in JS that this makes unnecessary. Arch13–14 named these sites:
  - session driver and engine eligibility;
  - grant admission and initial journal;
  - managed team, worker setup and managed member;
  - `run-program-port.ts`.
- Reduce the program setup costs named in [arch17-setup-profile.md](../perf/arch17-setup-profile.md):
  - `createTextMessage` plus `history.append` on the first turn;
  - the hop from tool-call to `program.execute`, currently +99 µs native and +132 µs WASM.
- **Acceptance:**
  - program-4 is ≥1.5× native and ≥1.0× WASM;
  - crossings per operation fall for agent-3x4, program-4 and team-3, with before and after numbers reported;
  - debt falls by ≥1,000 lines;
  - no regression on the other P1 workloads.

### M2. Provider and adapter setup

- Build Copilot (and the shared dual or OpenAI adapters) through one Rust constructor fed by one captured config snapshot. That constructor covers credentials, router and protocol, headers, runtime provider factory, configured adapter and catalog. Arch17 attributes about 4/5 of the P23 setup gap to Copilot construction.
- Keep generic callback paths only where the user supplied a callback.
- **Acceptance:** P23, P41 and P4 setup and whole test bodies meet the setup class in D3 (native ≤1.0× TS, WASM ≤2.0× TS), measured with the Batch 35 protocol.

### M3. History ingestion and compaction

- Add batched append: validate, clone and project many rows in a single Rust call, with public objects built once. 10,000 single appends currently take 535 ms native against 145 ms TS.
- Move compaction as one whole Rust operation that crosses only for the provider call and hooks.
- **Acceptance:** history append and compaction meet the single-operation class on both backends, and history-128 and history-4096 replay do not regress.

### M4. Streaming memory

- Profile the 20 MiB SSE case. The first suspect is simultaneous retention of encoded event bytes and the contiguous publication string in `rust/core/src/run_engine/session/publication.rs` (`Publication::protected_json`).
- Stream publications incrementally, or release bytes once they have been delivered.
- **Acceptance:**
  - peak RSS meets the memory class in D3;
  - WASM linear memory no longer grows to about 1 GiB;
  - the one-hour soak stays flat.

### M5S. Thin the JS shell (priority; added 2026-12-20, runs before the rest of M5)

Why: the handwritten core TypeScript is still about 12,950 lines at int32q (7,665 allowlisted shell plus 5,286 debt). Moving decisions file by file keeps a per-feature host file alive for every feature, so TS shrinks slowly. The target is the public API plus one generic, policy-free host layer.

Mechanism: a single host executor. Rust owns each operation as a state machine and returns the next coarse host action in the existing receipt, for example: call user callback `k` with these arguments, await this promise, `fetch` this request, emit this event, build public object `T` from this payload, or finish. The executor performs these actions mechanically and returns the outcome. Per-feature host modules are deleted as their domain moves over.

Constraints:
- Actions stay coarse: one action per callback, I/O or await. This is not a register VM, not a per-field exchange and not a straight-line host batch (see "Do not"). It adds no crossings per operation relative to the parent; the probe counts must hold.
- The executor contains no SDK policy. A branch on SDK meaning inside it is a D2 defect.
- D1 holds. Rust issues callback-result reads in the TS order, which the existing getter tests check.
- Edge (WASM) and native use the same executor.

Metric: handwritten core TS lines (`core` in `measure-core-debt.mjs`, shell plus debt) and generated facade runtime lines are reported per slice next to debt. Goal: core TS ≤ 6,000 lines by the end of M5S, then continue in M5/M6.

Order:
1. S0 (arch): build the executor plus a pilot domain (tool dispatch).
2. S1–S3 in parallel: session, team and history (runtime); engine, model, turn and embedding (wire); tool, program and MCP (arch).

Session and team debt, the largest items, move as part of their domain's state machine.

Verification for speed (user direction 2026-12-20: convert first, benchmark and optimize afterwards):
- During M5S, lanes run NO timing benchmarks and request no quiet windows.
- Each slice runs correctness checks only: focused tests on both backends, pinned shared fixtures (byte digests), API parity, getter logs, plus the cheap deterministic binding-call counts so that crossings cannot grow silently.
- The release gate (suites, packed, live) still runs per integration batch.
- The full balanced P1 runs once when M5S conversion is complete. Optimization slices follow from its results; D3 targets and stop-loss apply then.

#### M5S Direction B (approved by the user on 2026-12-20)

Measured result: coarse receipts with no added crossings moved only tens of debt lines per chunk (runtime −26, wire −55). Rust-driven live-handle flows removed 50–70% of each ported file: session −474, effects/model −566, tool −388. Each port added about 0.15–0.5 ms per op on native callback-heavy paths, and about 1–2 µs on WASM/Edge.

- Rust owns whole flows and state machines in js_glue modules and drives live JS objects through the generic Js trait: property reads, callback invocation, promise adoption, iterator reads. TS keeps only irreducible host plumbing.
- Added crossings are allowed during conversion. Each chunk reports named and low-level (N-API/WASM import) counts per op; counts only, no timing.
- Cost discipline while converting: group ordered plain reads, reuse cached keys and handles, and avoid intermediate JS objects.
- D1 stays exact: outputs, events, errors, callback order/count/args, getter reads and order, sync returns, microtask timing.
- Banned: typegen constant-table rewrites of TS conditions (`routes.k[Number(x)] === "label"`). A decision counts as moved only when Rust computes it at runtime.
- Every delivery passes the full forced-native suite, the full default suite and the gate's exact clippy/fmt commands.
- After conversion: one full balanced P1, then an optimization pass on any native path that misses D3.

### M5. Clear the remaining debt

- Go through the debt list from M0 and M1 (about 2,180 "internal" lines per Arch14). For each module, either move the whole operation into Rust or justify it onto the host-shell allowlist with a one-line reason.
- **Acceptance:** debt outside the allowlist is ≤5% of the M0 number, and every allowlist entry has a reason.

### M6. Final table, then the team roadmap

- Rerun the M0 table at the final tree and publish it as the release table in `docs/perf/`.
- Only after M6 resume team collaboration milestones C–E in [team-collaboration.md](team-collaboration.md).

## Slice report format (append to progress.md)

Every slice section starts with this block, before any narrative:

```
Target: <workload/metric>   Class: <D3 class>   Mechanism: <one line>
Declared gain: <x>          Achieved: <y>       Attempt: <1|2>   Stop-loss: <no|hit>
Crossings/op before → after: native <a → b>, WASM <c → d>
Debt lines before → after: <n → m>   Allowlist changes: <list or none>
Tests changed for D1 snapshot semantics: <list or none>
```

After that block, give the gate table with exit statuses and the paired timing table, as today. Keep each section under about 150 lines. Put raw tables and profiles in a separate file under `docs/perf/` and link to it.

## Do not

- Reintroduce getter-order replay as a gate, or add code whose only purpose is to preserve read order.
- Build register VMs, per-field host exchanges or "straight-line host batch" designs (Arch10–12).
- Add yields, GC turns or adapter special cases to benchmarks.
- Use any OpenAI model older than `gpt-6-luna`, or fall back to one.
- Touch `.providers/`, stage `packages/*/dist-*` or `.claude/`, or commit.
