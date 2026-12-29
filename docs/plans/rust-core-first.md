# Rust core first

Decided by the maintainer on 2026-12-28. This plan replaces the goal "as much Rust as possible". It applies to the branch `version-0.1.18-rust` from that day on. The audit behind it is in [architecture-audit.md](../perf/architecture-audit.md). The rules for daily work are in [WORKFLOW.md](../perf/WORKFLOW.md), the state is in [STATUS.md](../perf/STATUS.md).

## Goal

The Rust core is an SDK of its own. A Rust application uses it without JavaScript, TypeScript, Node.js, N-API or WebAssembly. The TypeScript SDK is one binding of this core. Python, C#, Java or other bindings can follow without a second implementation of the SDK's rules.

What has been built stays. The change goes step by step, not as a rewrite.

### Priorities

1. The Rust core works on its own.
2. Correctness and reliability.
3. Reuse by several languages.
4. Performance and use of resources.
5. Compatibility of the public TypeScript API, see [Compatibility](#compatibility).
6. Maintainability and developer experience.
7. The share of Rust lines is information only. It is no measure of progress.

### When a feature counts as migrated

All five must hold:

- Its logic and state are in the Rust core.
- A Rust application can use it through the public API.
- Its tests run without a JavaScript runtime.
- Native and WebAssembly share the implementation.
- No JavaScript object takes part in a decision or in the control of a flow.

Rust code that asks JavaScript for each property, or that is driven by JavaScript, does not count, wherever the lines are.

## Architecture

| Layer | Owns | Must not contain |
|---|---|---|
| **Rust core** (`rust/core`, crate `ai-agent-sdk-core`) | The state machines of runs, sessions, teams, tools, memory, history, model requests, providers' protocols, streams, retry, time limits, cancellation, permissions, budgets, accounting, observation, MCP and A2A decisions, recovery | I/O, a runtime, names or habits of JavaScript |
| **Host interface** (in the core, traits and effects) | Network, storage, tools, callbacks, clock, timers, files, external services, exporters. The core says what to do, the host does it and returns a receipt | Anything that only makes sense in one language |
| **Rust SDK** (`rust/host`, crate `ai-agent-sdk`) | A Tokio host, typed builders for agents, sessions, tools, models and teams, and the loop that performs effects | Rules that a binding would have to repeat |
| **Bindings** (`rust/native`, `rust/wasm`, `packages/*`) | Data conversion, lifetime of external resources, user callbacks, promises, streams and signals, errors of the language, the public API of the language | Business logic |

The core prefers Rust types: structs, enums, traits, ownership. JSON belongs to the edge of a binding and to the wire of a provider.

## How `js_glue` goes away

Before a module moves, its code is sorted:

- **A** business logic: moves into the core,
- **B** operations of a runtime: stay in the binding,
- **C** compatibility that only the TypeScript SDK needs: stays in the binding, in a place of its own,
- **D** dead or duplicate code: is removed after a check.

Not allowed: moving `js_glue` to another directory, an abstraction that only hides the dependency, an interpreter of JavaScript in Rust, generated code that hides rules. More lines of TypeScript are fine when the binding gets simpler and the core more independent.

## Performance

Performance work runs beside the migration, not after it. Every slice looks at CPU time, allocations, peak memory, serialization, cloning, calls between Rust and JavaScript, start time, throughput, p50, p95 and p99 of latency, and the size and memory of WebAssembly. A profile comes before every optimization.

First places to look: `serde_json::Value` on hot paths inside the core, JSON that is only made to pass data within Rust or to measure a size, repeated allocation, the privacy filter and the observation pipeline, the start of a session and of `AgentRuntime`, streams with tool calls, `embedMany`, the set-up of providers. JSON and dynamic dispatch are not replaced without evidence of their cost.

### Targets for native, against TypeScript 0.1.19

| Workload | Target |
|---|---|
| Simple request | at most 1.1 times the CPU |
| Request with one tool | at most 1.1 times the CPU |
| Streaming | at most 1.1 times the CPU |
| `AgentRuntime` | at most 1.1 times the CPU |
| Agent with several steps | at least 2 times the throughput |
| Many tool calls | at least 2 times the throughput |
| Memory | not above TypeScript for the same work |

These are proposed targets. They become a release gate after several stable measurements. WebAssembly and the Rust SDK get their own baselines from measurements. No threshold is loosened to pass.

TypeScript 0.1.19 is the product baseline. int32y and the latest integrations are the engineering baseline that shows regressions.

Every benchmark is committed with its source and fixtures, prints its environment, warm-up and rounds, keeps the raw results, checks that the outputs are equal, and separates CPU time, elapsed time and network time.

## Compatibility

The public TypeScript API and the behaviour that applications depend on stay. For each case we name what it is: a contract of the public API, behaviour that applications can see, compatibility that only JavaScript needs, an internal detail, or a fault of the TypeScript version. The core does not copy habits of JavaScript when the binding can keep the behaviour.

If a requirement costs much in architecture or speed, the reviewer writes down the behaviour, its cause, the cost, the reach and a proposal. **The maintainer decides before any breaking change.**

No new features during the migration, unless they are part of it.

## Vertical slices

Work is delivered in slices that are complete from the core to the binding:

1. read the present implementation,
2. name owners and dependencies,
3. design it for Rust,
4. implement,
5. test it with the Rust SDK alone,
6. test the native and WebAssembly bindings,
7. test the compatibility with 0.1.19,
8. compare the performance,
9. remove the old implementation when there is enough evidence,
10. have it reviewed by somebody who did not write it.

Each slice is one or a few commits that can be read and taken back on their own.

## Phases

| Phase | Content | State |
|---|---|---|
| 0 Architecture audit | which modules are independent, which rules sit in the wrong layer, duplicates and dead code, CI from a clean checkout, one set of benchmarks | done on 2026-12-29, see [architecture-audit.md](../perf/architecture-audit.md) |
| 1 Rust SDK foundation | typed public API, host interface, the loop that performs effects, a consumer crate, an agent from start to end in Rust. See [rust-standalone-acceptance.md](rust-standalone-acceptance.md) | 7 of 11 scenarios pass, 3 in part |
| 2 Critical runtime | session, `AgentRuntime`, direct runs, streaming, speed of observation | in work: session, stream, direct runs and observation are driven by packets, the start of a runtime, hooks, approvals and stores are open |
| 3 Providers and integration | embedding, registry, start of providers, MCP, A2A, network | embedding done, the HTTP call of a provider done, the rest open |
| 4 The rest of `js_glue` | the remaining families, duplicates, size of the binaries | open |
| 5 Release readiness | full regression, acceptance of the Rust SDK, native and WebAssembly, compatibility, performance and memory, installation of the packages, real applications | open |

## Progress report

STATUS.md keeps this table: Module, Rust independent, JS dependency, parity, native performance, WASM performance, remaining work. With it: the number of modules that run in Rust alone, the number that depend on JavaScript, business decisions that are still in a binding, performance against 0.1.19, memory and allocations, open regressions, risks, and questions to the maintainer.
