# Performance and migration workflow

This file records how the Rust migration and the performance work are run, so that any harness or agent can continue the process. The measured history of every slice is in [progress.md](progress.md).

## Goal and acceptance

The [maintainer's direction reset](../plans/perf-direction-reset.md) governs M0–M6. Rust core owns **100% of SDK decisions** on the Cargo, Node native and WASM/Edge paths.

- The npm and Rust installations behave the same. Edge Runtime (WASM) stays supported.
- The code must be stricter: strict Clippy for the workspace and for `wasm32`, and no `any` in TypeScript.

### D1 · Compatibility

At each public API entry capture the supplied options once as plain data and transfer one typed snapshot. Rust validates it and makes all decisions from it. Later mutations are invisible. Preserve byte-equal outputs, events, errors, messages and model requests against TS 65bdc1d, public types, error classes, package surface, cancellation and the order, count, arguments and timing boundaries of user callbacks including adapter streams, tools, hooks, memory stores and fetch.

Plain option, schema, configuration and definition property read order, read count, re-reading changed getters and exact validation stop points are outside the contract. Getter and ordered dispatch replay are informational only. Rewrite affected read-order tests for snapshot semantics and list each change in the slice report. Retain callback assertions. Include this release note when the behavior ships.

> Options are read once when an API is called. Getters and proxies on option objects are no longer re-read.

### D2 · Ownership

The [host-shell inventory](baseline-reset.md) measures hand-written core TS outside an explicit allowlist as debt. Each allowed module needs a reason. JS may capture inputs without defaults or validation, invoke user callbacks and fetch, handle promises, streams, AbortSignal and lifetimes, construct public objects from Rust data, and load or select bindings. A policy branch inside the shell is a defect. Never hide decisions in generated JS. Report Rust share for context only. Keep strict Clippy on both targets and no TypeScript `any`.

### D3 · Performance

| Class | Native | WASM |
| --- | --- | --- |
| Steady state, including concurrent throughput | ≥3× TS | ≥1× TS, report ratio |
| Short operations, including program, compaction, schema and append | ≥1.5× TS | ≥1× TS |
| Setup and cold, including P23/P41/P4 construction and whole bodies | ≤1× TS elapsed | ≤2× TS elapsed |
| Memory | Peak RSS ≤1.5× TS | 20 MiB stream linear memory ≤80 MiB and flat soak |

Use the [reset baseline](baseline-reset.md) for the workload definitions, including 1,000 held sessions. Treat every missed target as a defect. For unchanged workloads also compare to the parent over three runs of 24 adjacent pairs with a +3% ceiling. Investigate reliable smaller losses.

### D4 · Scope and stop-loss

Before coding, declare the target, class, mechanism and expected gain of at least 10% time saved, a named crossing reduction or at least 300 debt lines removed. A non-regression alone cannot qualify a slice. Stop after two misses, record them and move on. Keep direct host effects and coarse Rust operations. No per-field or per-register exchange, instruction interpreter or boolean-to-step plans. Build only touched carriers during development. Run full suites once per batch.

## Roles

- **Implementer:** one Codex agent at a time (currently `gpt-6.3-astra`, reasoning effort `medium`). It works in an isolated git worktree and never in the main checkout.
- **Reviewer:** reads every slice, verifies the claims against code and logs, and either accepts the slice or sends it back with concrete fixes. If a design or architecture is the cause of a problem, the reviewer orders a root-cause redesign instead of incremental tuning.

## Change flow (Changes → Staged Changes)

1. The implementer delivers a slice in its worktree and appends a section to `progress.md`. Start each section with the [slice report block](../plans/perf-direction-reset.md#slice-report-format-append-to-progressmd), before the narrative. Keep it under about 150 lines and link separate raw evidence. Each section lists every check with its exit status and test counts, an A/B table of median and minimum/maximum timings, and the crossing counts (binding entries and tracked Js operations).
2. The reviewer takes the worktree diff, excluding `packages/*/dist-*` and `target`. The reviewer runs `git apply --check`, then `git apply` into the main checkout. The patch stays **unstaged** (Changes). `--3way` is never used.
3. The reviewer runs the full verification below. The patch is staged only when every step exits 0:
   `git add -A -- . ':(exclude)packages/*/dist-*' ':(exclude).claude'`.
4. Anything that fails review is discarded and regenerated. Nothing is committed or pushed unless the maintainer asks.

## Full verification (all must exit 0)

```sh
export CARGO_BUILD_JOBS=4
pnpm rust:artifacts && pnpm workspace:build --concurrency=3 && pnpm build:cli
pnpm exec tsc --noEmit
cargo fmt --all -- --check
node scripts/check-rust-boundaries.mjs
node scripts/check-public-api.mjs <typescript-baseline-checkout>
node scripts/generate-public-types.mjs --check
cargo deny --locked check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy -p ai-agent-sdk-wasm --target wasm32-unknown-unknown --all-features -- -D warnings
cargo test --workspace --all-features -- --test-threads=4
node scripts/test-rust-runtime.mts native
node scripts/test-rust-runtime.mts wasm
node scripts/benchmark-live.mts --backend native
node scripts/benchmark-live.mts --backend wasm
node scripts/measure-rust-share.mjs
```

Also run the Edge Runtime check and the live integration tests:

```sh
node node_modules/vitest/vitest.mjs run --config vitest.integration.config.ts \
  tests/integration/codex.spec.ts tests/integration/copilot-embedding.spec.ts tests/integration/sdk-invariants-live.spec.ts
```

Run heavy suites in a memory-capped unit, for example `systemd-run --property=MemoryMax=22G`. Keep worker test runs focused, and run the full suites once per batch.

## Benchmarks

- For every timing, profiling or memory run, create `quiet-request` exclusively in the reviewer's scratch directory with the lane name. Wait for `quiet-granted` before measuring. Remove only your own request on exit. The reviewer owns the grant.

- Offline A/B runners: `scripts/perf/p1-agent-ab.mts` (agent, team, program, history, schema), `scripts/perf/p2-wire-ab.mts` (request, request-body, SSE, stream, embedMany, JSON), `scripts/perf/p3-boundary-ab.mts` (companions and micro workloads). Each runner compares TypeScript, native and WASM, and asserts equal output.
- Live benchmarks use the providers in `.providers`: `gpt-6-luna` for text generation and `text-embedding-3-small` for embeddings. Copilot is used for embeddings only. Never use an older OpenAI model, and never fall back to one after an error (see `AGENTS.md`).
- **Honesty rules:**
  - Do not add yields, GC or finalizer turns between samples to help one lane. Real applications do not pause between runs. Report the no-yield number as the headline.
  - Never special-case benchmark adapters. The direct path must call the user's real `adapter.stream` and `tool.execute`.
  - Report crossings next to timings.

## Security and safety rules

- Never edit, print or copy anything under `.providers/`. The SDK refreshes those credentials itself. Never print tokens.
- Exclude `.providers` and `.claude` from any copy or sync.
- Never stage `packages/*/dist-*` or `.claude/`.
- Watch disk usage. Release targets are large (about 26 GB per worktree), so delete old worktree targets when they are no longer needed.

## Architecture notes

- [diagnosis.md](diagnosis.md): why the first Rust port was slower. Rust was driving JS objects through the `Js` trait, with about 121k Rust→JS operations per agent-3x4 run.
- [run-engine.md](run-engine.md): the sans-IO run engine that replaced it. `start`/`resume` return `{effects, events, done}` with one boundary crossing per step. Rust owns the session, history, ledger, observation, team coordinator and mailbox.
- The other files in this folder describe individual state machines (stream decoder, turn, tool pipeline and schedule, journal batches, host effects, companions).

## Remaining work

Follow [M0 through M6 in the direction reset](../plans/perf-direction-reset.md#milestones-in-order). Team collaboration C–E resume after M6.

## Integration procedure (two parallel workers)

1. Snapshot the engine worker's verified tree with a temporary index: `GIT_INDEX_FILE=<tmp> git read-tree HEAD; git add -A -- . ':(exclude)packages/*/dist-*'; git commit-tree $(git write-tree) -p HEAD`. HEAD and the real index stay untouched.
2. In the wire worker's worktree, save its diff against its current base, `git reset --hard <snapshot>`, then `git apply --3way` the diff. 3-way apply is allowed only in worktrees, never in main. Resolve conflicts. Core ABI numbers are expected to conflict.
3. The wire worker runs the full gate on the rebased tree with the standard commands and settings. No changes to affinity, parallelism or timeouts. When every step exits 0, it writes a snapshot commit the same way.
4. In main, apply the diff from the previous integration commit to the new one with plain `git apply` (unstaged). Exclude `docs/perf` (synced separately) and `packages/*/dist-*`.
5. Prove tree identity: write a temporary-index tree of main's working copy and `git diff` it against the verified snapshot. It must be empty.
6. Build in main and run the live provider suite (Codex `gpt-6-luna`, Copilot embeddings only). Stage only when every step exits 0: `git add -A -- . ':(exclude)packages/*/dist-*' ':(exclude).claude'`.
7. If the live suite fails, leave the work unstaged, send the failure to the owning worker, and fold the fix into the next integration.
