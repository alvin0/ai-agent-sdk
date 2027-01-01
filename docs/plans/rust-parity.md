# Full parity of the Rust SDK

Set by the maintainer on 2026-12-30. This is the primary objective of the migration. It continues [rust-core-first.md](rust-core-first.md), which stays valid for the rules, the performance targets and the phases.

**Goal: a Rust SDK that is independent and complete.** Every public product capability of the TypeScript SDK has a Rust equivalent that an application can use, and that is tested, without Node.js, JavaScript, TypeScript, N-API or WebAssembly. TypeScript is a binding of it.

The 11 scenarios of [rust-standalone-acceptance.md](rust-standalone-acceptance.md) are the foundation. They do not prove parity. On 2026-12-30 a Rust agent can be defined with a model, instructions, tools, memory on or off and seven limits. The definition in TypeScript also has effort, output format, images and documents, native tools, skills, context sections, modes, compaction, options of the provider and more than twenty further limits.

## When a capability is complete

All of these, no exceptions:

1. The rules, the state and the order of steps are typed Rust outside `js_glue`.
2. A public item of `ai-agent-sdk` offers it. Applications do not build JSON text to use it.
3. A test that uses only public items runs it on a machine without Node.js, in `rust/consumer` or in `rust/host/tests`.
4. Where TypeScript 0.1.19 has the same behaviour, one fixture recorded on 0.1.19 is compared with both SDKs.
5. TypeScript reaches the same Rust implementation through its binding, and the `upgrade-*` tests of the area pass on 0.1.19, native and WebAssembly.
6. The old decision in `js_glue` or TypeScript is gone.

A capability that only makes sense inside a JavaScript host (IndexedDB, a Node request handler, `waitUntil` of an Edge function) is marked `binding` with a reason. The maintainer sees that list. If a Rust application has the same need in another form, the row names the Rust form and needs a test like any other.

Lines, percentages of Rust, file counts and the size of `js_glue` are not measures of completion.

## The matrix is executed

`rust/parity/features.json` holds one row for each capability: identity, area, the TypeScript exports and option fields it covers, the public Rust items, the tests, the state (`done`, `partial`, `missing`, `binding`) and what is open. `scripts/check-rust-parity.mjs` runs in CI and fails when

- a public export of a published package, a method of a public class or interface, or a field of a type that an application passes in, belongs to no row or to two (methods and nested input types since 2026-12-31, 17:05),
- a Rust item of a row does not exist in the public API,
- a `done` row names no test, or a test that did not run or did not pass,
- a row was `done` before and is not any more,
- a module of `js_glue` is in no row of `rust/parity/glue.json`, which records for each module its class (business logic, runtime specific, compatibility, dead), the decisions it still takes, and the core module that takes them over,
- the generated table [rust-parity.md](../perf/rust-parity.md) is older than the matrix.

The first state, on 2026-12-30: 118 capabilities, 3 done, 48 partial, 63 missing, 4 only for JavaScript.

Each finished part changes its rows in the same commit.

## Priorities since 2026-12-31

**Changed by the maintainer on 2027-01-01, 21:20:** independence of the Rust core, migration of the business logic and full parity come first. The search for ever rarer differences from 0.1.19 is over. Every part now has to remove a business module from `js_glue` or finish a row. The [19 confirmed differences](../perf/upgrade-check-0.1.19.md#open-faults) are corrected together with the code of their area, because a release still needs them. The work goes area by area, decisions, public Rust API and removal of the copy together:

1. Teams
2. Skills
3. Providers and authentication, with the protocols, embeddings and decisions
4. Run engine, with sessions, requests, reports and tools
5. History and the journal
6. Memory and compaction
7. Code mode
8. MCP, A2A and the sandbox
9. Observation and export, conformance, and the modules that nothing calls any more

At the start: 66 business modules, 39 modules without a caller, 78 partial rows.

The list below was set on 2026-12-31, 09:21. Its rules about what counts stay in force. They replace the order of the slices below, the contents of the slices stay.

Done: a Rust application builds, passes its tests and runs from the packaged crates in an image that has only Rust and a C linker, and this runs in CI, as does the check of normal and build dependencies on seven targets (P0, point 6 below). No row is `missing` any more (P1). CI has to stay green, a red job goes before everything else. The order from here on:

1. Regressions against 0.1.19 come first, at any time.
2. The two capabilities of the first list that were not finished: the task board (`board`) and the shared memory of a team (`team-memory`). **Done** on 2026-12-31.
3. The business modules of `js_glue`, in the order teams, skills, providers and authentication, run engine, history, memory, code mode, MCP.
4. The other `partial` rows, together with the modules of their area.
5. The complete benchmark on a release build of the current code: Rust alone, native add-on, WebAssembly, TypeScript 0.1.19. **Done** for `a479c303`, see [product-benchmark.md](../perf/product-benchmark.md). It runs again before a release.
6. A stronger proof that the Rust SDK stands alone: a runner that has only Rust, and a check of normal and build dependencies. **Done** in `a479c303`.

What counts:

- A row that goes from `missing` to `partial` is not finished. Only `done` counts, with an implementation from end to end and a comparison of its behaviour with 0.1.19, including wrong and unusual input.
- A module of `js_glue` does not count as migrated because its class changed. `glue.json` has to name the item of the core that decides now, the tests that cover it and what was removed from the glue. No decision may exist twice.

An audit on 2026-12-31 went through all 44 modules that had left the class `business` until then. Three of them had no changed line in that commit (`hook_settings`, `hook_decision`, `tool_flow/admission`). They only convert JavaScript values, their rules were in the core already. `copilot_router` still repeats two small rules and is cleaned up with the providers. `glue.json` listed 82 modules of kind `business` then, 76 on 2026-12-31 at 12:00, 75 at 14:20, 71 at 15:20, 68 at 16:05, 63 at 17:00.

The review of the team part at 15:20 found evidence that named functions of the core which are compiled only for the binding. No Rust application uses such a function, so the rule is not shared. `flow/member`, `flow/member/callbacks` and `managed/members` therefore stay `business`, `team_control_plane/receiver` is `business` again, and since 16:05 the check of the matrix refuses such evidence (`scripts/rust-parity/core-items.mjs`).

One lane works since 2026-12-31. The letters S and T of the parts are kept as names.

### Parts of P2

Every partial row belongs to one part. A part ends when its rows are `done` and the listed modules of `js_glue` have lost their decisions. A row that stays open keeps the exact missing point in `open` and moves to the next part by name, it is never closed with a narrower title.

| Part | Rows (identity in `features.json`) | Business modules of `js_glue` that go with it |
|---|---|---|
| S1 callbacks | intercept, hooks, lifecycle, commands, http-hooks, hook-config, questions, code | approval broker of the standalone path, user input tool, code mode and program grants |
| S2 tools | tools, parallel, tool-output, catalog, repetition, history | tool execution and admission, stream admission |
| S3 request | adapter, messages, effort, tools-choice, structured, images, documents, modalities, native-tools, provider-options, override-model, direct, standalone-compactor, estimation | definition host, identity checks, model metadata, compaction windows, compactor, history budget |
| S4 session and runtime | definition, copy, session, events, snapshot, runtime, errors, clock, limits, reports, counter-api, optimize | publication order, report budget, manual compaction, session options |
| S5 teams | deep, team, delegate, team-close, board, team-memory | managed workers, team control plane, results, roles, completion of a mode, action fusion |
| T1 protocols | mcp-client, mcp-stdio, mcp-server, mcp-auth, a2a-server | A2A executor and sessions, MCP catalog, tools and sign-in |
| T2 providers | registry, credentials, http, retry, failover, openai, anthropic, gemini, codex, copilot, antigravity, http2 | failover and discovery, retry policy, sign-in of Codex, Copilot and Antigravity, catalogs, HTTP surface |
| T3 wire formats | wire, responses, chat, anthropic-wire, gemini-wire | generation dispatch of the provider families |
| T4 observation | observe, export, fetch-export, otel, journal, privacy, logger | journal, privacy, observation lifecycle |
| T5 knowledge | context, instructions, skills, skill-files, memory, store | skill catalog, definitions and tools, memory capacity |
| T6 decisions and execution | decisions, typesafe, embedding, embed-http, conformance, sandbox, sandbox-run, sandbox-approval | decision runtime and client |

## Order

Each slice goes from the core to the public Rust API, the Rust test, the binding and the removal of the old decision. A slice is delivered in parts of at most a few hours.

| # | Slice | Contents |
|---|---|---|
| P0 | Matrix | both files, the check, the generated table, CI |
| P1 | Context | compaction that starts by itself, its options, the context optimizer, a spill store for large results, image retention, limits of the history |
| P2 | Definition and request | effort, maximum tokens, tool choice, output format with validation, images and documents as input with their policies, native tools, options of the provider, another model for one run, changed copies of an agent, all limits |
| P3 | Providers | OpenAI, Anthropic and Gemini as named providers with their dialects, model catalog, credentials, embeddings over HTTP, then the logins of Codex, Copilot and Antigravity with file stores |
| P4 | Hooks and people | all lifecycle hooks, tool interceptors, stored approvals, questions to the user, command and HTTP hooks, settings files |
| P5 | Knowledge | context sections, project instructions, skills, skills from files, typed task memory |
| P6 | Modes and teams | deep mode, commentary, managed teams with roles, board, shared memory, progress and delegation, peers |
| P7 | Protocols | MCP client over HTTP and stdio, MCP server, A2A client and server |
| P8 | Operations | journal with recovery, HTTP exporter, OpenTelemetry, redaction, logger, diagnostics, model registry |
| P9 | Execution | sandbox policy and backends, code mode, decisions, conformance suites for authors of providers |
| P10 | Binding | what is left of `js_glue` after the slices: only conversion, callbacks and identity of JavaScript values |

Performance work goes on beside the slices. The open regressions of [STATUS.md](../perf/STATUS.md) stay open until they are measured again, and no slice may make a workload slower.

## Rules that stay

- Public behaviour of the TypeScript SDK does not change. A difference that cannot be avoided is reported before it is made.
- No new product features, except where Rust needs its own form of an existing one.
- No logic of the SDK runs in a JavaScript interpreter. The one use of an engine is the optional feature `code-mode-quickjs`, off by default, which runs programs written by a model like the package of the same name. No dependency on JavaScript hidden behind an abstraction, no business logic in generated code.
- No threshold, limit or test is loosened to make a check pass.
- Live tests use `gpt-6-luna` or newer and never run in CI.
