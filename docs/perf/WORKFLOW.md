# Performance and migration workflow

This is the **single source of truth** for how the Rust migration and the performance work are run. [perf-direction-reset.md](../plans/perf-direction-reset.md) keeps the background and the milestone history; when it and this file disagree, this file wins. The current state is in [STATUS.md](STATUS.md). The slice log is in [progress.md](progress.md), and older logs are in [archive/](archive/).

## Goal and acceptance

Rust makes **every SDK decision** on the Cargo, Node native and WASM/Edge paths. TypeScript keeps the public API and the code that connects to JS: calling callbacks and `fetch`, promises, streams, and creating public objects.

The migration is **done** when all of these hold:

- Debt (core TS outside the allowlist) is **≤571 lines**.
- agent-3x4 and team-3 take **≤1.5× int32y** on native and WASM, measured on a quiet machine. Every other workload takes ≤2.0×.
- The full gate, the packed gate and the live suite pass.
- The npm, Cargo and Edge installations behave the same (D1).

The target is the debt number above, not a percentage of lines in Rust. Code that only connects to JS is not converted to raise the Rust share.

Also required: strict Clippy for the workspace and for `wasm32`, no TypeScript `any`, and Rust files ≤400 lines (`check-rust-boundaries`).

### Metrics

1. **Primary: migration debt**, the core TS outside the host-shell allowlist in `scripts/measure-core-debt.mjs`. Files already on the allowlist are not converted unless step 2 of the plan needs it.
2. **Secondary: total handwritten core TS and deleted files.** They are reported, but they do not decide whether a chunk is accepted.
3. **Crossings per operation** for the fixed workload set, see D3.
4. Every number in a slice report comes from `node scripts/perf/slice-report.mjs --base <base> [--head <rev>] [--counts <file>]`. Agents write only the narrative. The reviewer verifies by rerunning the script.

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
- **One-pass readers.** When Rust would need a crossing for each property of a caller's object, an allowlisted module may read the object in one JS pass (`primitives/json-check.ts`, `agent/tool/schema-snapshot.ts`). The pass collects facts. Rust supplies the limits and the facts that end the pass, and turns the result into the verdict or the error. The pass keeps its state in own data and uses built-ins captured at load. `internal/rust-host/history-freeze.ts` is older than this rule: it collects facts in the same way, but with live built-ins, like the published TypeScript.
- **Allowlist changes are a separate step.** A conversion slice never edits the allowlist. To add a file, the lane submits an allowlist request with each file's reason and the lines that prove it is plumbing only. The reviewer audits that request on its own and applies it, or rejects it.
- No decision tables. Typegen constant-table rewrites of TS conditions (`routes.k[Number(x)] === "label"`) are banned. A decision has moved only when Rust computes it at runtime. Never hide logic in generated JS, templates or interpreters, and never use `eval` or `Function`.
- **Generated TypeScript is checked.** `scripts/check-generated-logic.mjs` takes a digest of the branches, comparisons, defaults and throws in every generated source file and compares it with `scripts/generated-logic-reviewed.mjs`. A new file, or any change of that logic, fails the check. The reviewer changes that list, not the author of a conversion. Allowed are presence checks, copying, binding and cleanup. A limit, a default, an order, a retry, a validation outcome or a status belongs in Rust. There are two exceptions. A signature can state the default of a public parameter when the original API does, and Rust receives the value. The QuickJS worker isolate has no Rust runtime, so it checks its launch data, the reply size and the argument JSON itself.

### D3 · Performance

- **Quiet measurements only.** The P1 smoke counts only when it runs on a quiet machine, with no lane and no build running. Loaded runs hide regressions: the same int33g build measured 1.57× under load and 1.90× quiet.
- **Integration limits (blocking).** Every workload on every backend must be ≤2.0× int32y and ≤1.15× the previous integration. The smoke runs **before** the full gate.
- **Crossings (blocking for a chunk).** A chunk that raises the crossings of agent-3x4 or team-3 against its base is not accepted. The ceilings in [crossing-ceilings.json](crossing-ceilings.json) are reported as warnings.
- **Final target:** agent-3x4 and team-3 ≤1.5× int32y, every other workload ≤2.0×. Left for later: the 1.25× mark, provider setup speed and program-4.
- **Reference against the original TypeScript.** The table below is compared and reported in step 4. It does **not** block steps 1–3.

| Class | Native | WASM |
| --- | --- | --- |
| Steady state, including concurrent throughput | ≥3× TS | ≥1× TS, report ratio |
| Short operations (program, compaction, schema, append) | ≥1.5× TS | ≥1× TS |
| Setup and cold (P23/P41/P4 construction, whole bodies) | ≤1× TS elapsed | ≤2× TS elapsed |
| Memory | Peak RSS ≤1.5× TS | 20 MiB stream linear memory ≤80 MiB, flat soak |

- **Hot-path rule (2026-12-21).** Any loop that runs once per event, step, turn or tool call must cost a fixed, small number of crossings per iteration, independent of payload size:
  - Rust owns the loop state and emits one batched receipt per step;
  - a policy-free TS consumer performs that receipt;
  - JS handles are captured once at setup.

  Live-handle driving (Direction B) is for cold paths only: setup, admission, errors and the user-callback boundary. See [slices/perf-recovery-design.md](slices/perf-recovery-design.md).

### D4 · Scope and stop-loss (per goal)

- Before coding, each chunk declares its target files, the mechanism, and the expected core TS reduction or named crossing cut.
- Stop-loss applies to the **goal**, not the slice name. After two misses the goal moves to the **Needs redesign** list in STATUS.md. Reopening it needs a short design note that the reviewer approves first, covering: the profile, the root cause, and a mechanism that is clearly different from the previous ones. Renaming a slice does not reopen a goal.
- No per-register VM or instruction interpreter. Live-handle access through the Js trait is allowed under the cost discipline: group ordered plain reads, cache keys and handles, avoid intermediate objects.

## Roles and lanes (one lane, since 2026-12-22)

- **Implementer:** exactly one Codex lane at a time (`gpt-6.3-astra`, reasoning effort `xhigh` since 2026-12-27), in its own git worktree, never in the main checkout. No new lane starts until the current one has delivered or stopped.
- The lane may edit every file its task names, including the bindings and the shared trait. No other lane is running, so file ownership is not split.
- **Reviewer:** assigns the work, reviews each batch once for D1 (behavior review, table-pattern grep, slice-report numbers), and accepts it or returns it with concrete fixes. The reviewer checks on the lane at least every 20 minutes.
- **Stop points.** The reviewer stops and asks the maintainer only for a large change of the plan: a different design or goal for a step, a clear miss of the step 2 stop point, a changed final target, or a relaxed D1. The reviewer decides small questions (a narrow miss of a smoke limit, a rerun, the order of work), records the decision with its numbers in STATUS.md, and reports it.

## Chunk delivery

1. A batch is 300–400 lines and is reviewed once.
2. Before delivery, the lane runs only: the related tests on both backends, `cargo fmt --all -- --check`, both Clippy runs (workspace and `wasm32`) and `node scripts/check-rust-boundaries.mjs`. A batch that touches `rust/wasm` or `rust/native` also runs wire-bindings and companion-bindings. The lane runs no full suites.
3. The lane writes its details to `docs/perf/slices/<chunk>.md` and **does not edit progress.md**. It writes the commit SHA to `<chunk>.commit`, and commits WIP about every 30 minutes.
4. A conversion batch never edits the allowlist. The reviewer approves allowlist changes separately, with a reason for each file.

## Integration (end of each step)

The full gate runs only at the end of a step, while no lane is running.

1. Merge the accepted batches in the merge worktree with `git apply --3way`. That is allowed in worktrees only, never in main. Renumber the core ABI, and run fmt, clippy and boundaries.
2. In main, use plain `git apply` of the diff from the previous candidate, and prove tree identity with a temporary index.
3. Build the artifacts and run the quiet P1 smoke against int32y and against the last committed integration. If a limit is clearly exceeded, stop before the gate. The reviewer may accept a narrow miss (about 0.01×) and records it in STATUS.md.
4. Run the checks of the repository's CI (28 steps), then the release gate: fmt, clippy, wasm-clippy, artifacts (the seven small WASM packages build in two lanes), workspace, cli, tsc, boundaries, generated, generated-logic, api, wire- and companion-bindings, the native/WASM/default suites, the Edge and Node tests, cargo tests and deny. Then run the packed gate (28 checks) and the live suite.
   - **The checks of the repository's CI** belong to the gate too: `pnpm lint`, `pnpm workspace:typecheck`, `pnpm check:docs`, `pnpm check:human`, `pnpm check:supply-chain`, `pnpm test:packages`, the format check of the type generator, the type checks and binding contracts in `rust/tests`, and Clippy for each WASM feature on its own. Run them before the release steps, because `workspace:typecheck` rebuilds `dist`. Until int57 they were not part of the gate, and several of them failed unnoticed.
   - If the live suite fails only on "the real model must actually produce the marker", rerun that file three times. Three passes count as a pass.
5. When everything passes, stage with `git add -A -- . ':(exclude)packages/*/dist-*' ':(exclude).claude'` and **commit locally** as `intNN: …`. Never push.
6. Append the `slice-report` block and the gate table to progress.md, and update STATUS.md.
7. **Clean up:** remove merged worktrees and their `target/` directories. Before each removal, check that `git status` is clean. Use literal paths only, never paths built from command output.

If a gate step fails, leave the work unstaged, send the failure to the lane, and fold the fix into the same step.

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
