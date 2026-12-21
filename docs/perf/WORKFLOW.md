# Performance and migration workflow

This is the **single source of truth** for how the Rust migration and the performance work are run. [perf-direction-reset.md](../plans/perf-direction-reset.md) keeps the background and the milestone history; when it and this file disagree, this file wins. The current state is in [STATUS.md](STATUS.md). The slice log is in [progress.md](progress.md), and older logs are in [archive/](archive/).

## Goal and acceptance

Rust core owns **100% of SDK decisions** on the Cargo, Node native and WASM/Edge paths. TypeScript keeps the public API and policy-free host plumbing only.

- The npm and Rust installations behave the same. Edge Runtime (WASM) stays supported.
- Strict Clippy for the workspace and for `wasm32`, no TypeScript `any`, Rust files ≤400 lines (`check-rust-boundaries`).

### Metrics

1. **Primary: handwritten core TS lines and deleted files.** These are `core` in `scripts/measure-core-debt.mjs` and the count of deleted core files. Moving a file onto the allowlist does not change them.
2. **Secondary: migration debt** (core TS outside the host-shell allowlist). It is reported, but it is not the success measure of a slice.
3. **Crossings per operation** (named binding entries and low-level N-API calls / WASM imports) for the fixed workload set. These are capped, see D3.
4. Every number in a slice report comes from `node scripts/perf/slice-report.mjs --base <base> [--head <rev>] [--counts <file>]`. Agents write only the narrative. Reviewers verify by rerunning the script.

### D1 · Compatibility (Direction B, binding)

Every change must be byte-identical to the parent in public behavior:

- outputs, events, errors (class, identity and message), messages and model requests;
- the order, count, arguments and receivers of user callbacks (`adapter.stream`, `tool.execute`, hooks, memory stores, `fetch`);
- getter reads on user objects (count and order). JavaScript reads `obj.m` before it evaluates the arguments, and Rust call sites must do the same;
- sync versus async returns, microtask timing, iterator pacing and `return()`, abort reasons, cleanup and error precedence;
- public types, error classes, package surface, and the `name`/`length` of public functions.

The engine must produce error text itself, in dot form (`port.capture is not a function`). Only an identifier chosen by the minifier may differ in packaged builds. The earlier "capture options once, getters not re-read" relaxation is **withdrawn**: Rust drives live JS objects and reproduces the parent's reads.

### D2 · Ownership and the allowlist

- Core TS outside the allowlist in `measure-core-debt.mjs` is debt. An allowlisted module may contain only these:
  - capturing input with no defaults or validation;
  - calling user callbacks and `fetch`;
  - promise, stream, AbortSignal and lifetime plumbing;
  - constructing public objects from Rust data;
  - binding loading.

  A branch on SDK meaning inside it is a defect.
- **Allowlist changes are a separate step.** A conversion slice never edits the allowlist. To add a file, the lane submits an allowlist request with each file's reason and the lines that prove it is plumbing only. The reviewer audits that request on its own and applies it, or rejects it.
- No decision tables. Typegen constant-table rewrites of TS conditions (`routes.k[Number(x)] === "label"`) are banned. A decision has moved only when Rust computes it at runtime. Never hide logic in generated JS, templates or interpreters, and never use `eval` or `Function`.

### D3 · Performance

| Class | Native | WASM |
| --- | --- | --- |
| Steady state, including concurrent throughput | ≥3× TS | ≥1× TS, report ratio |
| Short operations (program, compaction, schema, append) | ≥1.5× TS | ≥1× TS |
| Setup and cold (P23/P41/P4 construction, whole bodies) | ≤1× TS elapsed | ≤2× TS elapsed |
| Memory | Peak RSS ≤1.5× TS | 20 MiB stream linear memory ≤80 MiB, flat soak |

While conversion is running, these cheap guards replace full benchmarks:

- **Crossing ceiling.** For each workload in [crossing-ceilings.json](crossing-ceilings.json), low-level crossings per operation must stay at or below **2× the int32y count**, on both native and WASM. A chunk over a ceiling is blocked: `slice-report` exits 3. A workload that is already over its ceiling may not grow, and the owning lane must bring it back under the ceiling before it delivers new conversion work in that area.
- **P1 smoke per integration.** Each integration runs a quick P1 smoke without a quiet window. It only catches regressions larger than 1.5× against the previous integration; it does not score anything.
- After conversion, run one full balanced P1, then optimization slices against the targets above.
- **Maintainer decision 2026-12-21: option B (temporary relaxed ceiling).**
  - Until conversion is complete, the crossing ceiling in crossing-ceilings.json is a **warning**. slice-report still prints OVER CEILING, and the chunk report must list the overruns.
  - The blocking limit is **time**: the interleaved p1-smoke against the int32y archive must be **≤2.0×** on every workload and backend. A chunk or integration above 2.0× is blocked.
  - Each integration also must not regress more than 1.15× against the previous integration.
  - After conversion: one optimization phase against the original targets (≤1.25× int32y, crossings within the ceilings).
  - The hot-path rule stays as guidance for new code.
- **Hot-path rule (2026-12-21).** Any loop that runs once per event, step, turn or tool call must cost a fixed, small number of crossings per iteration, independent of payload size:
  - Rust owns the loop state and emits one batched receipt per step;
  - a policy-free TS consumer performs that receipt;
  - JS handles are captured once at setup.

  Live-handle driving (Direction B) is for cold paths only: setup, admission, errors and the user-callback boundary. See [slices/perf-recovery-design.md](slices/perf-recovery-design.md).

### D4 · Scope and stop-loss (per goal)

- Before coding, each chunk declares its target files, the mechanism, and the expected core TS reduction or named crossing cut.
- Stop-loss applies to the **goal**, not the slice name. After two misses the goal moves to the **Needs redesign** list in STATUS.md. Reopening it needs a short design note that the reviewer approves first, covering: the profile, the root cause, and a mechanism that is clearly different from the previous ones. Renaming a slice does not reopen a goal.
- No per-register VM or instruction interpreter. Live-handle access through the Js trait is allowed under the cost discipline: group ordered plain reads, cache keys and handles, avoid intermediate objects.

## Roles and lanes

- **Implementers:** three Codex lanes (`gpt-6.3-astra`, reasoning effort `medium`), each in its own git worktree, never in the main checkout.
- **File ownership.** Each lane owns an explicit file list, recorded in STATUS.md, and may not edit another lane's files. Shared files (the binding trait, the ABI lines, `measure-core-debt.mjs`) change only through the reviewer, or through the one lane STATUS.md names as owner.
- **Reviewer:** reviews each chunk for D1 with a behavior review, a table-pattern grep and the slice-report numbers. It accepts the chunk, or returns it with concrete fixes and orders a redesign when the design is the cause. The reviewer steers each lane at least every 20 minutes.

## Chunk delivery

1. Each lane works on the **latest integration base** and uses its assigned ABI number.
2. Before delivery, the lane passes all of these:
   - `cargo fmt --all -- --check`;
   - `cargo clippy -j1 --workspace --all-targets --all-features -- -D warnings`;
   - the `wasm32` clippy (`-p ai-agent-sdk-wasm --target wasm32-unknown-unknown`);
   - `node scripts/check-rust-boundaries.mjs`;
   - focused tests on both backends;
   - the full forced-native suite (`node scripts/test-rust-runtime.mts native`);
   - the full default suite (`pnpm exec vitest run`);
   - pinned digests, getter logs and API parity.
3. The lane writes its details to `docs/perf/slices/<chunk>.md`, and **does not edit progress.md**. It writes the commit SHA to `<chunk>.commit`, and commits WIP about every 30 minutes.

## Integration (fixed cadence)

Integrate after every 2–3 chunks per lane, or once a day, whichever comes first.

1. Merge the accepted chunks in the merge worktree with `git apply --3way`. That is allowed in worktrees only, never in main. Renumber the core ABI, and run fmt, clippy and boundaries.
2. In main, use plain `git apply` of the diff from the previous integration commit. Copy `docs/perf` and prove tree identity with a temporary index.
3. Run the release gate: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, api, wire- and companion-bindings, the native/WASM/default suites, the Edge and Node tests, cargo tests and deny. Then run the packed gate (28 checks), the live suite and the P1 smoke.
4. When everything exits 0, stage with `git add -A -- . ':(exclude)packages/*/dist-*' ':(exclude).claude'` and **commit locally** on the working branch as `intNN: …`, one commit per integration. Never push.
5. Append the `slice-report` block and the gate table to progress.md (about 15 lines per chunk, with links to `slices/`), and update STATUS.md.
6. All lanes move to the new base.
7. **Clean up:** remove merged review and lane worktrees and their `target/` directories. Before each removal, check that `git status` is clean. Use literal paths only, never paths built from command output.

If a gate step fails, leave the work unstaged, send the failure to the owning lane, and fold the fix into the next integration.

## Benchmarks and providers

- Offline A/B runners: `scripts/perf/p1-agent-ab.mts`, `p2-wire-ab.mts`, `p3-boundary-ab.mts`. They compare TS, native and WASM, and assert equal output.
- Live runs use the providers in `.providers`: `gpt-6-luna` for generation and `text-embedding-3-small` for embeddings. Copilot is used for embeddings only. Never use an older OpenAI model, and never fall back to one (see `AGENTS.md`).
- Honesty rules:
  - no yields or GC turns between samples;
  - no special-casing of benchmark adapters;
  - report crossings next to timings.

## Security and safety

- Never edit, print or copy anything under `.providers/`. Never print tokens. Exclude `.providers` and `.claude` from copies.
- Never stage `packages/*/dist-*` or `.claude/`. Commit locally per integration only; never push.
- Never `rm` paths built from command output; use literal paths. Keep disk usage below about 85%.

## Architecture notes

- [diagnosis.md](diagnosis.md) and [run-engine.md](run-engine.md) cover the history of the boundary costs and the sans-IO engine.
- Direction B (approved 2026-12-20) lets Rust js_glue modules own whole flows and drive live JS handles.
