# Rust-majority migration roadmap

Goal: more than 99% of SDK source lives in Rust, while installing through npm or
through Cargo gives the same behaviour. Edge runtimes stay supported.

## Measurement

`node scripts/measure-rust-share.mjs` reports Rust and JavaScript/TypeScript code
lines (blank and comment lines excluded) under `rust/*/src` and `packages/*/src`.
Generated files are excluded and listed. The target is a Rust share of at least 99%
of code lines.

Baseline (2026-12-04, raw lines): Rust 19,625 · TS/JS 115,213 (14.6% Rust).

## Target architecture

1. **Portable core (`rust/core`).** Owns the domain model (messages, blocks, tool
   schemas, errors), the agent loop, memory and history, provider wire protocols
   (request building plus JSON/SSE decoding), registry/retry/failover, embeddings,
   observability, teams, and companion logic (MCP, A2A, sandbox, code mode).
   The core is sans-IO: all I/O is expressed as typed *effects* (HTTP fetch,
   stream read, tool/hook callback, clock, random, sleep, filesystem, process).
2. **Rust host (`rust/host`, new).** Executes effects with tokio/reqwest/std for
   applications that depend on the crate directly. Same core, same decisions.
3. **JavaScript bindings (`rust/native` napi, `rust/wasm` wasm-bindgen).** Expose
   coarse handles (agent, session, registry, provider, codec ...) taking serialized
   configuration plus one host object that executes effects.
4. **npm packages.** Thin public facades: serialize options, register user
   callbacks with the effect host, rehydrate results into the public classes.
   Public exports and declarations stay compatible (`scripts/check-public-api.mjs`).
5. **Runtime selection.** Node/Bun: napi carrier, fallback embedded WASM.
   Browser/Deno/worker: embedded WASM. workerd and Next.js `edge-light`: WASM
   imported as a static module. The TypeScript compatibility path is removed.
6. **Parity.** Shared JSON fixtures under `tests/fixtures/parity/` are replayed by
   the TypeScript suites (npm install) and by Rust integration tests (Cargo
   install). The existing public-API test suites stay the behavioural oracle.

## Benchmark policy

Every phase ends with `node scripts/benchmark-live.mts` using the signed-in
providers under `.providers/`: generation with `gpt-6-luna` (Codex provider) and
embeddings with `text-embedding-3-small` (Copilot provider). Results are appended
to `docs/evaluations/rust-migration-benchmarks.md`.

## Review workflow

Codex (gpt-6.2-sol, medium) implements each task. Work lands in the working tree
(unstaged). The reviewer runs the gates, reads the diff, and stages only accepted
hunks. Rejected work is discarded and regenerated.

## Phases

| Phase | Scope | Status |
| --- | --- | --- |
| P0 | Share metric, live benchmark harness, baseline numbers | done |
| P1 | Effect-host protocol (Rust + JS executor + Rust host crate), edge-light on static WASM | done |
| P2 | Protocol codecs: responses, chat-completions, anthropic-messages, gemini-interactions (full request/stream codec in Rust) | done |
| P3 | provider-http and providers (openai, anthropic, gemini, codex, copilot, antigravity, typesafe) | in progress: shared transport/SSE/error pipeline and Copilot policies migrated |
| P4 | Core leaf modules: errors, message, primitives, contract, stream, http, platform, logging | todo |
| P5 | Core runtime: registry, retry, failover, model calls | todo |
| P6 | Core embedding, observation, observability | in progress: embedding migrated |
| P7 | Core agent: tool, memory, history, loop/turn, mode, team, define/session | in progress. Rust drives session construction and admission, the hook lifecycle, turns and model rounds, final retries, draft transitions, and parts of team scheduling. |
| P8 | Core composition | in progress. Rust drives activation and rollback, runtime lifecycle, queue policy, option capture, persistence outcomes, and embedding registration. |
| P9 | Companions: mcp, mcp-server, a2a, sandbox, code-mode(+quickjs), decision-adapter, testkit, observability-* | in progress: sandbox and decision adapters migrated, with Rust policies for A2A, Code Mode, QuickJS and MCP, plus conformance sequencing and observability companions |
| P10 | Node packages: auth-node, sandbox-node, mcp-node(-server), hooks-node, instructions-node, skill-filesystem, observability-node | in progress. Rust handles auth routing and HTTP/2 decisions, sandbox process policies, skill traversal, hook and instruction policy, MCP stdio tracking, and observability journals. |
| P11 | Remove remaining TS implementations, generated facades, final parity, packed and live checks | todo |

## Progress log

| Date | Step | Rust share (code lines) | Tests (default run) |
| --- | --- | ---: | --- |
| 2026-12-04 | Baseline | 13.45% | 440 files, 5593 passed |
| 2026-12-04 | P0-P1 (metric, benchmark, host I/O, bridge, edge-light WASM) | 14.0% | 441 files, 5596 passed |
| 2026-12-04 | P2 protocol codecs | 18.61% | 444 files, 5757 passed |
| 2026-12-04 | P3a transport pipeline, P9 sandbox | 20.66% | 446 files, 5954 passed |
