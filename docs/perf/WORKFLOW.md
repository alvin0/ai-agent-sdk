# Performance and migration workflow

This is the **single source of truth** for the daily work. The goal and the phases are in [rust-core-first.md](../plans/rust-core-first.md), set by the maintainer on 2026-12-28. When an older plan disagrees, these two win. The current state is in [STATUS.md](STATUS.md), the audit in [architecture-audit.md](architecture-audit.md), the slice log in [progress.md](progress.md), older logs in [archive/](archive/).

## Goal and acceptance

The Rust core is an SDK that works **without JavaScript**. The TypeScript SDK is one binding of it.

A feature is migrated when all of these hold:

- its logic and state are in the Rust core;
- a Rust application can use it through the public API;
- its scenario in [rust-standalone-acceptance.md](../plans/rust-standalone-acceptance.md) passes without a JavaScript runtime;
- native and WASM share the implementation;
- no JavaScript object takes part in a decision or in the control of a flow.

Also required: strict Clippy for the workspace and for `wasm32`, no TypeScript `any`, and Rust files ≤400 lines (`check-rust-boundaries`).

### Metrics

1. **Primary: modules that run in Rust alone**, and business decisions that are still in a binding. STATUS.md has the table.
2. **CPU, throughput and memory against TypeScript 0.1.19**, see D3.
3. **Information only:** lines of `js_glue`, core TS outside the allowlist, the share of Rust. More lines of TypeScript are fine when the binding gets simpler and the core more independent. `scripts/measure-core-debt.mjs` still runs, so that growth is seen and explained. Its number of 571 is no goal any more.
4. Numbers in a report come from a script that is in the repository, not from an agent's text.

### D1 · Compatibility (Direction B, binding)

The public TypeScript API and the behaviour that applications rely on stay as in 0.1.19. For a difference we name its kind: contract of the public API, behaviour that applications can see, compatibility that only JavaScript needs, internal detail, or fault of the TypeScript version. The first two stay. The third lives in the binding, not in the core. If a requirement costs much in architecture or speed, the reviewer reports behaviour, cause, cost, reach and a proposal, and **the maintainer decides before any breaking change**.

What "the same behaviour" covers:

- outputs, events, errors (class, identity and message), messages and model requests;
- the order, count, arguments and receivers of user callbacks (`adapter.stream`, `tool.execute`, hooks, memory stores, `fetch`);
- getter reads on user objects (count and order). JavaScript reads `obj.m` before it evaluates the arguments, and Rust call sites must do the same;
- sync versus async returns, microtask timing, iterator pacing and `return()`, abort reasons, cleanup and error precedence;
- public types, error classes, package surface, and the `name`/`length` of public functions.

For the TypeScript SDK the engine produces error text itself, in dot form (`port.capture is not a function`). Only an identifier chosen by the minifier may differ in packaged builds. A binding that reads the options of the caller once per call, in the order of 0.1.19, and hands typed data to the core keeps this rule. The core itself does not read properties.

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
- **Baselines.** TypeScript 0.1.19 is the product baseline. int32y and the last integration show regressions of the engineering.
- **Targets on native against 0.1.19:** simple request, one tool, streaming and `AgentRuntime` ≤1.1× the CPU; agents with several steps and many tool calls ≥2× the throughput; memory not above TypeScript for the same work. They become a gate after several stable runs. WASM and the Rust SDK get baselines from measurements.
- **Regression limit (blocking).** No workload gets slower than 1.15× the previous accepted state on the same machine without an explanation that the reviewer accepts. A threshold is never loosened to pass.
- **Every benchmark** is committed with source and fixtures, prints its environment, warm-up and rounds, keeps the raw results, checks that the outputs are equal, and reports CPU time, elapsed time and network time apart. The comparison with 0.1.19 is `scripts/perf/product`, for a young and a steady process. A target is met only when both states meet it.
- **Every slice** also looks at allocations, peak memory, serialization, cloning, calls between Rust and JavaScript, start time, p50/p95/p99, and the size and linear memory of WASM. A profile comes before an optimization.
- **Calls between Rust and JavaScript** are counted for the fixed workloads. A slice that raises them on a measured path says why.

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

## Vertical slices

A slice goes from the core to the binding: read the present code, name owners and dependencies, design it for Rust, implement, test with the Rust SDK alone, test native and WASM, test compatibility, compare performance, remove the old implementation, independent review. Before a module of `js_glue` moves, its code is sorted into A (business logic: core), B (operations of a runtime: binding), C (compatibility of the TypeScript SDK: binding), D (dead or duplicate: remove). Moving the code to another directory, an abstraction that only hides the dependency, an interpreter, and generated code that hides rules are not allowed.

**Commits.** Each part that works is committed locally as soon as its checks pass. A commit has one subject, can be read, and can be taken back on its own. Changes do not wait in the working tree for a gate, and no commit collects thousands of files.

## Chunk delivery

1. A slice is delivered in parts that compile on their own, so that each can become a commit. The reviewer judges the architecture and the real effect, not only that checks pass or lines fall.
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
5. When everything passes, stage what is left with `git add -A -- . ':(exclude)packages/*/dist-*' ':(exclude).claude'` and **commit locally** as `intNN: …`. Never push.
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
