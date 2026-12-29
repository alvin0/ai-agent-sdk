# Architecture audit, 2026-12-29

Phase 0 of [rust-core-first.md](../plans/rust-core-first.md). It describes commit `fa9a1da6`, before stage G4.

**How it was made.** Four readers went through `js_glue` in parallel, one family each, and sorted it into the classes of the plan. The reviewer checked the main claims against the source. The shares are estimates from reading, not counts. Not every file was read in full. Nothing here proves that two implementations behave the same; that is the task of the slice that removes one of them.

## Result

1. **The engine is independent, its door is not.** `run_engine` (76,000 lines) decides runs, sessions, teams, tools, history, memory and compaction without JavaScript. Its public entry points take and return JSON text (`JsonSession::start(&str) -> String`). There is no typed agent, session, runtime or team for a Rust application.
2. **The loop that performs the effects exists only in `js_glue`.** The engine emits effects and waits for receipts. The only complete driver is `js_glue/run_effects/engine` with `js_glue/session/flow`, and it keeps its state in JavaScript objects.
3. **Providers have no trait.** Outside `js_glue` the core has traits for the host and a byte stream, but none for a model, a provider or an embedder. A Rust application has to join policies, headers, codec and HTTP by hand.
4. **Some code without JavaScript still thinks in JavaScript.** `composition`, `team`, `observability`, `agent_loop` and others decide by asking the host to read properties of an object by name. A Rust application would have to answer questions such as "keys" and "readMany".
5. **About a seventh of the audited `js_glue` is dead or a second implementation** of a rule that `run_engine` already has.

## `js_glue` by class

A = business logic, B = operations of a runtime, C = compatibility of the TypeScript SDK, D = dead or duplicate.

| Family | Lines | A | B | C | D |
|---|---:|---:|---:|---:|---:|
| Providers, MCP, A2A, sandbox, auth, observation exporters | 42,600 | 30% | 49% | 19% | 1% |
| Run effects, tools, hooks, model calls, composition | 36,500 | 26% | 50% | 22% | 2% |
| Agents, turns, teams, decision, skills | 36,000 | 18% | 22% | 18% | 42% |
| Sessions, history, memory, compaction, journals | 28,500 | 25% | 37% | 19% | 18% |
| **Together** | **143,700** | **25%** | **40%** | **20%** | **15%** |

The other 10,900 lines are shared helpers of the binding (values, errors, calls). They were not sorted.

So roughly 36,000 lines hold rules that belong in the core, and 21,000 lines can go after a check. The remaining 86,000 lines are work of a binding. They shrink when the core stops asking for single properties, not by being moved.

### Second count, evening of 2026-12-29

After stage G4 and the lanes S1, S2, T1 and T2, each file was sorted by its main role. The classes are again estimates, and a file counts as a whole, so the numbers are not directly comparable with the table above.

| Class | Lines at `d040d150` | Largest groups |
|---|---:|---|
| A business logic | 19,296 | agent 3,545, session 2,843, provider 2,013, journal 1,090, mcp 808, a2a_executor 495, skills about 1,070, root files 5,615 |
| B operations of a runtime | 65,744 | root files 13,049, agent 8,502, provider 5,625, composition 5,392, session 4,692 |
| C compatibility of the TypeScript SDK | 34,424 | root files 13,311, provider 6,265, agent 3,788, host_helpers 1,920 |
| D dead or duplicate | 10,017 | agent 7,474, ledger 877, root files 1,285 |
| **Together** | **129,481** | |

Of the rules in the table below, those of phase 1 have moved, also the time limit of a summary, approvals, drain and close of a runtime, the plugin transaction and the prepared call. The live team has followed: `Team` runs in the core and a Rust application uses it. Linked and remote members, phase 3 and phase 4 are open.

## Rules that exist only in `js_glue`

Grouped by the phase that moves them. Paths are relative to `rust/core/src/js_glue`.

| Phase | Rule | Where |
|---|---|---|
| 1 | Which request a stage of a run sends: tool choice, system text, output format, order of the tool schemas | `run_effects/engine/input.rs`, `turn_catalog.rs` |
| 1 | Order of a model call: abort, registration, prepare, normalize, resolve, project, validate, stream | `model_stream.rs` |
| 1 | End of a run: stages, which error wins, mapping of a failure to class, code and message | `session/flow/finish.rs`, `session/flow/failure.rs` |
| 1 | How long to wait after an abort, which tool ignored it | `run_effects/engine/linger.rs` |
| 1 | Precedence of a definition and a session: memory, tool sources, limits | `composition/session_config.rs` |
| 2 | Time limit of a compaction summary. **A Rust host has no such limit today** | `compactor.rs`, `run_effects/compact.rs` |
| 2 | Approval with changed arguments, nested calls of a program | `tool_flow/approval.rs`, `tool_flow/child.rs` |
| 2 | The live team: wakes, lease of a member, set-up and close of a worker, order of an update, join of the lead | `session/managed/*`, `session/flow/join.rs` |
| 2 | Drain and close of a runtime | `composition/operations*` |
| 2 | Durable operations, spill store and its reader, approval broker, action fusion, code mode options | `agent/tool_execution.rs`, `agent/spill_*`, `agent/approval.rs`, `agent/action_fusion.rs`, `agent/code_mode/*` |
| 3 | Failover: owner of replay state, name of the member model, empty catalogs | `failover/*` |
| 3 | Precedence of the retry options, plugin transaction, a prepared call that runs once | `retry_adapter.rs`, `registry_plugin*`, `registry_prepared.rs` |
| 3 | Login and refresh of Codex and Copilot | `provider/codex_*`, `provider/copilot_*` |
| 3 | A2A session pool and execution guard, swap of the MCP tool catalog | `a2a_executor/*`, `mcp/surface_*` |
| 4 | Durability of the advanced journal, admission of skills, routes of the decision runtime, role presets | `journal/*`, `skill_*`, `decision/runtime.rs`, `host_helpers/roles.rs` |

## Code without JavaScript that still asks for JavaScript objects

These modules use the bridge `io::bridge` / `PolicyEffect` (number of files): composition 38, team 23, observability 17, run_engine 14, agent_loop 14, leaf 13, skill 10, observation 7, node 7, mode 7, agent_definition 7, memory 5, history 5, others 25.

The bridge is not wrong in itself: it is how a policy asks for an effect. It is wrong where the effect is "read this property". Those policies get typed input when their slice comes. They count as **not independent** until then.

## Two implementations of one rule

| Rule | First | Second | Keep |
|---|---|---|---|
| Session | `js_glue/session.rs` with its helpers | `run_engine/session` | engine |
| Turn loop | `agent_loop`, `execution::TurnDriver`, `host::run_turn` | `run_engine` | engine |
| Scheduling of tools | `js_glue/agent/loop_schedule.rs`, `agent_loop/schedule_policy.rs` | `run_engine/schedule*` | engine |
| Authorization of a call | `js_glue/agent/tool_pipeline` | `run_engine/authorization.rs`, `tool_policy*` | engine |
| Managed team | `js_glue/agent/managed_*` | `run_engine/session/team_sessions` | engine |
| Compaction | `memory/compactor.rs` | `run_engine/compaction_*` | engine |
| Run report | `js_glue/ledger/*`, `accounting/*` | `run_engine/report*` | engine |
| Retry backoff | `leaf/retry.rs` | `execution/retry.rs` | to decide in the slice |
| Journal | `js_glue/journal/*` | `observability/companion/runtime_journal` | second |
| Copilot token cache | `js_glue/provider/copilot_token_cache.rs` (in use) | `provider_copilot.rs` `cache*` (only in tests) | the core one, after it is proven equal |

Several first versions are still reached through public classes (`History`, `AgentMemory`, `ContextCompactor`, `AgentTeam`, `runToolCalls`). The classes stay. They get the engine behind them.

## Dead code

Checked by name in `packages/*/src`, `rust`, `tests` and `scripts`. Each removal still needs a build and the suites, because wrappers are generated and some tests call the raw binding.

- The old turn loop and the old managed team in `js_glue/agent`: about 7,100 to 8,500 lines. Only generated wrappers and a few tests name them.
- `RunLedger` behind `createLedger` (1,200 lines), `session_seal.rs`, `session/lifecycle/compact.rs`. The published 0.1.19 does not export the class, so only tests of this repository need it.
- `captureTeamOptions`, `staged_conflict`: no caller.
- 48 operations of dispatch tables. Stage G4 removes 27 of them.

## Bindings

`packages/*/src` has 60,000 lines of TypeScript without generated files, most of them types. The files with the most branches outside the core package were read:

- `protocol-openai-chat-completions/src/history-reads.ts` **holds a rule**: which reasoning goes back to the model (only the turn after the last message of the user, only of the same model and protocol). The Rust codec decides the same for its short form (`wire/chat/request/slots.rs`). The rule belongs in the codec alone. Phase 3.
- `packet.ts` of the same package, `sandbox/src/call.ts`, `provider-http/src/stream/parser.ts` and the adapters of the providers copy fields and pack or unpack data. No rule was found in the parts that were read.
- Not read: `a2a/src/client/io.ts`, `provider-http/src/configurable/installed.ts`, `mcp-server/src/server/prepared-tool.ts`, and the files of the core package `internal/rust-host/run-*`, `local-observation.ts` and `history-batch.ts`. Their slices in phase 2 and 3 do it.

## CI from a clean checkout

The job `boundary-build` was run on a clean clone:

| Step | Result |
|---|---|
| install, `test:lint`, `lint:boundaries`, boundary fixtures, docs, human coverage, `lint:code` | pass |
| `workspace:build`, `workspace:typecheck`, `build:cli`, `tsc --noEmit` | **fail** |

Cause: `packages/core` reads `target/sdk-wasm/sdk.d.ts`, and nothing in this job builds it. The failing `tsc` needs `dist` of the packages. The job `functional` builds the Rust artifacts first and is not affected. **Fix:** one job builds the artifacts once, both jobs use them.

## Benchmarks

- The probes that gave the numbers of stages G0 to G3 are outside the repository. They have to be committed with fixtures, environment, rounds, raw results and a check of the outputs.
- [final-benchmark.md](final-benchmark.md) says that agent-3x4 is 3.04 times as fast as TypeScript. **This could not be reproduced.** The same shape of work gives 1.2 to 1.8 times on a busy machine, with the build of that time as well as with the present one. Neither the shape (three runs or one), nor the mode, nor compaction explains it. The number is not to be quoted until a quiet run of the committed benchmark explains the difference.
- Limits were written for int32y. The plan now compares with TypeScript 0.1.19.

## Risks

| Risk | What we do |
|---|---|
| A typed API that copies the TypeScript API instead of fitting Rust | the first slice is one agent from start to end, reviewed before more follows |
| Two drivers of effects, one in `js_glue` and one in Rust, drift apart | rules move into the engine first, the drivers only perform effects |
| Removing a second implementation changes behaviour that applications see | the slice compares both on the published 0.1.19 before the removal |
| Benchmarks on a shared machine | only quiet runs count, both sides in the same process, outputs compared |
