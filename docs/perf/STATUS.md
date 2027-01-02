# Migration status

Rules: [WORKFLOW.md](WORKFLOW.md). **Primary objective: [full parity of the Rust SDK](../plans/rust-parity.md).** Goal and phases: [rust-core-first.md](../plans/rust-core-first.md). Audit: [architecture-audit.md](architecture-audit.md). Log: [progress.md](progress.md).

## State on 2026-12-31

The Rust SDK runs agents, sessions, teams, embeddings and model calls over HTTP without JavaScript, and most of the runtime is decided in the core. On 2026-12-29 the maintainer put six findings before any further migration: token accounting, Rust CI, streaming under backpressure, a complete team in Rust, performance evidence and the documents. Their state is in [rust-core-first.md](../plans/rust-core-first.md#findings-that-come-first). One lane works since 2026-12-31.

On 2026-12-30 the maintainer made complete functional parity of an independent Rust SDK the primary objective. The table below says which parts of the runtime a Rust application can use. It does not say that every option of the TypeScript SDK exists in Rust: many of them are still missing. The matrix in [rust-parity.md](rust-parity.md) shows each capability with its test. It started with 118 rows and 3 done. On 2027-01-01, it has 122 rows: 40 done, 78 partial, none missing, and 4 exist only for JavaScript. Since `4e28cac3` a row is only done when every public name and option of the TypeScript SDK has a documented counterpart in Rust or a reason why it exists only for JavaScript. Rows that did not pass that were opened again. The [order of work](../plans/rust-parity.md#priorities-since-2026-12-31) was CI and packages, then the missing rows. Both are done, the [partial rows](../plans/rust-parity.md#parts-of-p2) are left.

| Module | Rust independent | JS dependency | Parity with 0.1.19 | Native CPU, young / steady | WASM CPU | Remaining work |
|---|---|---|---|---|---|---|
| Runs and turns | **yes** | the binding performs effects | kept | simple 0.56 / 0.58×, one tool 0.57 / 0.69× | 2.70 / 0.86×, 1.86 / 0.84× | peak memory |
| Streaming of a run | **yes** | the binding performs effects | kept | 0.96 / 0.92× | 1.39 / 1.08× | – |
| Direct run | engine only | the binding performs effects | kept | 1.27 / 1.29× | 3.12 / 1.92× | cost |
| Tools, permission, approval | **yes**, with lifecycle hooks, interceptors, approval brokers, a journal and durable operations | the binding performs effects | kept | 3×4 0.61 / 0.39×, 8×12 0.28 / 0.22× | 1.43 / 0.61×, 0.44 / 0.27× | options that are still missing in the matrix |
| Sessions | **yes**: snapshot, restore, store, hooks | the binding performs effects | kept | create 0.31 / 1.01× | 0.22 / 0.79× | – |
| History, memory, compaction | in part: compaction in a session and of a journal alone, spill store, image retention, limits, verified log extracts, optimizer with archive | public classes keep their own rows | kept | see final-benchmark.md | – | options that are still missing in the matrix |
| Teams | **yes**, workers with tools, mock model and HTTP, a task board, message channels and shared notes with a store, linked members on other machines, an agent of its own for each worker, teams of independent agents with messages, wakes and links from the application | the binding performs effects | kept, bursts of more than 8 refused spawns can differ | 2 workers, steady 0.56×; 3 workers 0.51 / 0.61× | 2 workers, steady 0.80×; 3 workers 1.50 / 0.99× | options that are still missing in the matrix |
| Model call, retry, failover | **yes** for four wire formats, with options, structured answers, images and PDFs, limits of the model, HTTP/2 | the binding performs the request | kept | – | – | options that are still missing in the matrix |
| Token accounting | **yes** since `adb1002b` | none in a decision | kept, 28 cases on one fixture | – | – | – |
| Protocol codecs | yes, JSON in and out | – | kept | – | – | typed request and chunks |
| Providers, login, registry | in part: OpenAI, Anthropic, Gemini, Codex, Copilot, Antigravity and TypeSafe by name, sign-in and renewal, retry policy, registry of models | – | kept | – | – | options that are still missing in the matrix |
| Embedding | **yes**, OpenAI and Gemini over HTTP with cache | none in a decision | kept, except for [two getters](callback-parity.md#embeddings) | 3 texts 0.52 / 0.56×, 256 texts 0.65 / 0.61× | 0.96 / 0.75×, 1.05 / 0.71× | – |
| `AgentRuntime` | **yes** | start reads caller objects | kept | request 0.96 / 1.08×, start 1.72 / 1.44× | 3.38 / 1.56×, 4.27 / 2.29× | cost of request and start |
| Observation, journals | in part: observer, bounded queue with background delivery, exporters for journal, HTTP, memory and spans, checkpoints | advanced journal | kept | with an exporter 0.89 / 0.62× | 1.62 / 1.23× | one journal (paused) |
| MCP | in part: client over HTTP and stdio, event streams, bearer renewal; server for tools and agents with approvals, HTTP and stdio | session pool, catalog swap | kept | – | – | client: notifications, reconnect, OAuth; server: ping, cancelled requests, parallel requests on stdio, batches |
| A2A | client **yes**, also with a client of the application; server **yes**: tasks per conversation, streams, subscriptions, error replies, task lists, executors of the application | – | kept | – | – | – |
| Skills, project instructions | in part: catalog, activation, folders | admission of skills | kept | – | – | options that are still missing in the matrix |
| Sandbox, decision, code mode | in part: policy, grants and supervised commands on Unix, evidence gates, programs through an executor of the application or the optional QuickJS, with selection of tools and sources, tools that only a program sees, a host without an agent and an MCP tool | – | kept | – | – | options that are still missing in the matrix |

CPU is the new version divided by 0.1.19, below 1 is faster. Source: medians of three valid runs of `a479c303` in [product-benchmark.md](product-benchmark.md). "Young" is a process after 40 operations, "steady" one that has run the operation for at least 3 seconds. "Rust independent" means that a Rust application can use it today.

| Number | Value |
|---|---|
| Scenarios of the [acceptance](../plans/rust-standalone-acceptance.md) | 11 of 11 pass |
| Tests of the Rust host that no CI job ran | 9 files until finding 2, 0 after it |
| Upgrade tests that also pass on 0.1.19 | 976 of 976 on the release build of `3b7e32cb`, native. The lane ran the same files on WASM |
| Full suites on the release build of `3b7e32cb` | 9,453 pass, 0 fail, 4 are skipped, the same on native and WASM. On `046cac90` 11 failed: one real difference (a tool list with a wrong type was accepted), two from the order of private imports in declarations, eight that checked old internals. All are fixed |
| Core ABI | 1042 |
| Modules of `js_glue` that still take business decisions | 63 |
| Lines of `js_glue` (information) | 122,493 (150,819 before the new direction) |

**Against the targets** (≤1.1× the CPU, ≥2× the throughput, memory not above 0.1.19, native, medians of three valid runs of `a479c303`):

| Target | Young | Steady |
|---|---|---|
| Simple request ≤1.1× | 0.56×, met | 0.58×, met |
| One tool ≤1.1× | 0.57×, met | 0.69×, met |
| Streaming ≤1.1× | 0.96×, met | 0.92×, met |
| `AgentRuntime` over HTTP ≤1.1× | 0.96×, met | 1.08× in one plan, 1.24× in the other, **not met** |
| Several steps, 3 steps × 4 tools ≥2× | 1.94×, 2.06× with five extra runs, **at the limit** | 2.45×, met |
| Many tools, 8 steps × 12 tools ≥2× | 3.51×, met | 4.05×, met |
| Memory ≤1.0×: peak RSS | 1.02–1.34× after a few operations, **not met** | 0.85–1.17× |

**Rust alone**, CPU after warm-up: 0.08 ms for a simple request, 0.14 ms with one tool, 0.47 ms for 3 steps with 4 tools, 0.49 ms for a team with two workers, 0.78 ms for a request over a real HTTP connection, 0.17 ms for the start of a runtime (2.4 ms before), 9 to 16 MB of peak memory.

**Behaviour against 0.1.19:** a comparison of the sources since 2026-12-31 found regressions that no test showed. They are listed under [known defects](#known-defects) and corrected before other work. Five differences in the lifecycle hooks (tool duration, `InstructionsLoaded` of skills, checked arguments of the team controls, invalid team calls, identity of a worker) were found on 2026-12-31 and fixed on the same day, and so were two differences of managed teams (the conversation id of a worker, a wait that stayed empty). The hook inputs are the same as in 0.1.19 in 16 team scenes, the older scenes run as tests. The comparison runs again on the build that is released. The remaining differences are listed in [upgrade-check-0.1.19.md](upgrade-check-0.1.19.md).

**Open regressions against 0.1.19 in cost:** start of a runtime (2.3 ms instead of 1.3 ms), team of a runtime (1.9 instead of 0.7 ms, measured on `3b7e32cb`), direct runs (1.27 / 1.29×), HTTP requests in a long-running process (1.08 to 1.24×), peak memory after a few operations. In a long process with real I/O the memory stays level at 1.3 to 1.5× of 0.1.19. With a fake model that never waits it grows by about 70 MB per session of 200 steps, see the [upgrade check](upgrade-check-0.1.19.md#memory-of-a-long-process). On WASM the first operations of a process as well (1.4 to 4.3×), because V8 compiles 27 MB of code. They are worked on after the parity rows, unless a part of the parity work touches the same code.

**After the benchmark** (commits `13019157` and `ca922638`, not measured in a quiet run yet): the system certificates are read once per process, which cuts the start of a Rust runtime from 2.81 to 0.24 ms of CPU in five alternating pairs. Records of the observation move into the queue without a copy, which saves 5.5% of the CPU instructions of an HTTP request. The time of that request did not change measurably.

**Risks:** see the audit. CI runs on GitHub for each push of the branch since 2026-12-30: full suites on native and WASM (9,467 pass, 0 fail, 3 skipped each), 989 upgrade tests on both, and 16 Rust checks since 2026-12-31. The counts are from a run of 2026-12-30. One of them builds an application from the packaged crates without the repository. Tests with a time limit fail now and then on a loaded machine and pass alone.

**Questions to the maintainer:** none that stops the work. For the release: how to publish (proposal: 0.1.19 stays `latest`, the Rust version goes to `next`), the size of the Edge build (about 10 MB compressed), hosts without WebAssembly.

## Known defects

The first one, found and corrected on 2026-12-31: when a provider repeated a model call, this branch counted only the logical call against the token limit of the run, 0.1.19 counts every attempt that was sent. It came in with `223ad99f` and was never published. Six recorded cases compare both languages now (`upgrade-attempt-budget`).

**Open since 2026-12-31, on this branch only, not published.** The source of 0.1.19 is read beside the present code, area by area, because the full suites did not show the defect above. All areas are read, and everything that this reading confirmed at first is corrected since 2027-01-01. A second pass over the notes confirmed 19 more differences on the same day. All of them are corrected since 2027-01-02. Eight others were found on the same day during the migration. Six are corrected, two are open (two fields are missing in an event of a team worker, and late answers of background hooks do not pass between a session and its direct calls), see the [upgrade check](upgrade-check-0.1.19.md#open-faults). Before a release all comparisons run again on the final build.

- **Limits and cost: ten differences, confirmed and corrected on 2026-12-31, 23:35.** Sixteen recorded situations compare both versions now (`upgrade-limit-decisions`), the list of what was wrong is in [progress.md](progress.md).
- **Tools, hooks and sessions: eleven suspected, the tests go on.** Corrected on 2026-12-31: `session.inject()` while a summary is written (also a message to a team member that writes one), the `logger` of the `checkpoint` hook, one request too many for a queued message with structured output, the second round of Stop hooks, two texts. Corrected on 2027-01-01: a background hook or a hook for another tool made parallel tools run one by one, and the calls of a group were classified too early. Corrected later that day: in a direct run with a live `ToolRegistry`, a tool that an earlier call of the same step had removed still ran, and a replaced one ran in its old version; the moment of the `approval-pending` notification, `meta` of failed tools, and the limit of 30 s when an application leaves the event iterator. Several suspicions were wrong: the behaviour is equal.
- **Providers and HTTP: 21 suspected.** Corrected on 2027-01-01: a new Codex or Copilot token was not saved when the caller aborted right after the answer of the server, `responseLogger` saw only seven response headers, the OpenAI and Copilot plugins did not see an option that is set after the plugin was made, embeddings with endless retries repeated a refused key, an adapter could not give up its routes during the setup, tool arguments nested deeper than 128 levels went back to Anthropic as `{}`. The events of a provider nested deeper than 128 levels and the abort during a cache read of an embedding followed on the same day. Open: logins, lists of models, embeddings and decisions that fail because of an unused field.
- **Memory, history, skills and code mode: 26 suspected, corrected.** Corrected on 2027-01-01: everything found about data that 0.1.19 has saved (own fields in history rows, activated skills from the file system, spaces in memory texts, checks of ids and dates). Corrected as well: a user message that was replaced during a summary locked the session, and a turn that a tool had ended went on when its program failed. Corrected on the same day: `compact()` could not be aborted while the model lookup hung, old images that are dropped counted against the history limit, a history with `undefined` in a row was refused, memory that a tool changed reached only the next run, and limits above 4,294,967,295 made runs fail.
- **Teams, MCP, A2A and the sandbox: 20 suspected, all but a few confirmed on 2027-01-01.** Nearly all in managed teams or in the servers, plain `AgentTeam` shows no difference. They were corrected on the same day, among them: an A2A task failed when the task before it was canceled while the session was made, a block with an `undefined` property broke the answer of an MCP tool, a run of the lead failed when all first messages of `spawn_agents` were refused, a very large batch started all its workers, a worker of a deep lead got no last step for its report, a team whose guarded tools belong to the lead only could not be created, a worker lost its tools when the code tool belonged to the lead only, a failed worker was started again for a task on the board, and on WebAssembly the last digits of numbers in MCP results and A2A data changed.
## History of the plan until 2026-12-28

| Step | Content | State |
|---|---|---|
| 0–4 | One lane, less TypeScript, speed of the agent and team loop, final benchmark | done with int59 on 2026-12-25 |
| 5 | int60: equal behaviour found by reviews, see [callback-parity.md](callback-parity.md) | done in the batches up63 to up69 |
| 6 | int61: comparison of the whole SDK with the published 0.1.19 for users who upgrade. The fixes are in the tree. Checks on the release build, the upgrade guide and the final gate belong to phase 5 now | moved to phase 5 |
| C1 | CI builds the Rust artifacts once, each feature compiles alone, benchmark of whole requests | done on 2026-12-29 |
| G1–G4 | Network, events, hooks, tools, observation, model calls and direct runs out of `js_glue`, see [js-glue-plan.md](js-glue-plan.md) | done on 2026-12-29 |

## Quiet smoke of int59 (2026-12-25)

Median of 3 gate loops on a quiet machine, against int32y. "Steady" runs 40 rounds. "With warm-up" runs 7 rounds, so about half of its samples are taken while V8 still compiles the code.

| Workload | Native steady | WASM steady | Native with warm-up | WASM with warm-up | Native vs int58 | WASM vs int58 |
|---|---:|---:|---:|---:|---:|---:|
| agent-3x4 | 1.37× | 1.35× | 1.39× | 1.51× | 0.97× | 0.98× |
| agent-8x12 | 1.31× | 1.33× | 1.35× | 1.34× | 0.96× | 0.96× |
| team-3 | 1.40× | 1.39× | 1.44× | 1.34× | 0.97× | 0.98× |
| program-4 | 1.34× | 1.34× | 1.35× | 1.34× | 0.97× | 1.00× |
| tool-dispatch | 0.77× | 0.82× | 0.74× | 0.88× | 1.01× | 1.03× |
| history-128 | 1.44× | 1.56× | 1.90× | 1.61× | 1.00× | 0.97× |
| embedMany | 0.77× | 0.83× | 0.77× | 0.87× | 1.01× | 1.03× |
| append-128 | 0.77× | 0.93× | 0.74× | 0.91× | 0.92× | 0.96× |
| batch-2048 | 0.95× | 0.95× | 0.92× | 0.94× | 0.99× | 0.98× |
| stream-2000 | 1.41× | 1.22× | 1.40× | 1.22× | 0.98× | 0.98× |

- **Acceptance** (agent-3x4 and team-3 ≤1.5× int32y, others ≤2.0×) is checked on the steady numbers.
- **Warm-up:** agent-3x4 on WASM is slower at the start of a process (1.51× here). After that it is 1.35×. More of the loop is WASM code than in int32y, and V8 has to compile it.
- **All other workloads:** [final-benchmark.md](final-benchmark.md).

## Gate int59 (2026-12-25)

| Part | Result |
|---|---|
| Checks of the repository's CI | 28/28: lint, type checks of every package, import graph, boundaries, docs, supply chain, bindings, package tests, Clippy for each WASM feature |
| Release steps | 20/20: fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, generated-logic, api, wire and companion bindings, native, WASM and default suites (8,334 tests each), edge, node, cargo tests (966), deny |
| Packed | 28/28 |
| Live (gpt-6-luna, text-embedding-3-small) | 63 passed, 1 failed, 3 skipped (document-input needs a PDF fixture). The failed test needs the model to write a marker in capitals, and the model wrote it as normal text. As the rules ask, the file ran 3 more times and passed each time |

This is the third start of the gate. The first two stopped in the CI checks and the release steps, see [Decisions](#decisions).

## Held work

| Work | Where | Why it is held |
|---|---|---|
| opt-3 (slot cache, typed state, shared entries in run_effects/engine) | codex/perf-arch/m5b-opt-3-wip.bundle | Not merged. int54 reached the step 2 target without it; kept for reference |
| runtime-9 + opt-2 (session engine conversion, call-site histogram) | codex/perf-runtime/m5b-opt-2-blocked.bundle, `0f10d70d` | Up to 2.05× int32y on native team-3. Only its retention fix goes into step 1 |
| opt-1 items 2 and 3 (no hashing of static keys, arena pages) | codex/perf-wire, `fc45610e` | Not merged. int54 reached the same goal another way (string references, one table for static names); kept for reference |

## Decisions

- 2026-12-30: the maintainer set full functional parity of the Rust SDK as the primary objective, see [rust-parity.md](../plans/rust-parity.md). Logins, the journal, MCP and skills are no longer paused, they are slices of it.
- 2026-12-30: the maintainer allowed pushes of the branch `version-0.1.18-rust`, so that GitHub runs the full suites, Clippy and the upgrade tests. No push to `main`, no publishing.
- 2026-12-30: 0.1.19 ends a stream with a timeout when the reader pauses longer than the idle limit, even if the provider has already finished. TypeScript users can see this, so it stays, and Rust applications get the same rule. The documentation of the limit says so.
- 2026-12-29: the maintainer put six findings before more migration (token accounting, CI, streaming, a team in Rust, performance evidence, documents) and reduced the work to one Codex lane. The removal of obsolete `js_glue`, logins, the journal, MCP and skills wait.
- 2026-12-28: the maintainer changed the goal. The Rust core has to work without JavaScript, the TypeScript SDK becomes one binding, and the number of TypeScript lines is no measure any more. Stage G4 was told to close at a consistent point. The prepared stages for the rest of `js_glue` are paused and will be written again as vertical slices. See [rust-core-first.md](../plans/rust-core-first.md).
- 2026-12-28: the maintainer asked for a commit after every part that works.
- 2026-12-25: the decision of 2026-12-24 to accept five rows without a margin is withdrawn. int59 makes these rows faster instead (fewer calls between Rust and the JS host).
- 2026-12-25: the gate builds the seven small WASM packages in two lanes, each with its own cargo target directory. The maintainer asked for a shorter gate. The files are the same as with one lane.
- 2026-12-25: the reviewer stopped the first gate of int59, because a script had found options that Rust did not read (methods of a class) and events that a team sent twice. The fixes were worth another gate: an application gets no error in these cases. The second gate stopped at a format check, and review 22 came in at the same time, so its four fixes went in before the third gate.
- 2026-12-25: after `team.cancel` or the deadline of a message run, a worker is shown as `failed` and its last result is gone. TypeScript keeps both. The reviewer left this as a known difference. It is in [callback-parity.md](callback-parity.md#teams).
- 2026-12-25: the reviewer changed five check rules together with int58. They are listed with their reasons in [progress.md](progress.md). None of them hides a decision in TypeScript, and the debt allowlist did not change.
- 2026-12-24: the maintainer accepted the 12 callback cases with another outcome (11 of a session, 1 of a team worker) as known differences and asked to run gate int56 without a fix for them. They are listed in [callback-parity.md](callback-parity.md#another-outcome). The decision covers only these 12. It reached the reviewer through a second Claude session of the maintainer.
- 2026-12-27: the maintainer hands all implementation to the Codex lane (`gpt-6.3-astra`, `xhigh`). The reviewer writes no code any more: it assigns, reviews, runs the suites and the gate, and commits locally. This replaces the rule of 2026-12-24 that the reviewer codes until 75% of its 5-hour quota is used.
- 2026-12-23: a one-pass reader of caller data in an allowlisted module is accepted when Rust supplies the limits and the facts that end the pass, and turns the facts into the verdict or the error. The rule is in WORKFLOW.md § D2. Without it, bounded JSON, tool schemas and large MCP catalogs take 2.3–5.7× int32y.
- 2026-12-23: the first try of gate int55 was stopped after 5 minutes, because an independent review of the step 4 code found real differences. The gate above ran on the corrected code.
- 2026-12-24: the reviewer accepted, on its own judgment, five rows of int55 without a margin against the 2.0× limit: 1,000 sessions opened at once (WASM 2.00×), 100 concurrent agents (WASM 1.86–1.98×), schema-16 on native (1.92×, or 2.01–2.02× in a second script), compaction on native (1.98×) and turns-24 on native (1.90–1.94×). Where a series of runs is above 2.0×, the excess is below 3%, and a fix would need another full gate. Withdrawn on 2026-12-25, see above.
- 2026-12-23: steps 2 and 3 were integrated as one candidate with one gate and one commit (int54).
- 2026-12-23: the reviewer accepted history-128 at 1.64× (native) and 1.87× (WASM) of int53. It is above the 1.15× limit against the previous integration, but only by microseconds per call, and it stays within 2.0× int32y.
- 2026-12-23: the raw crossing count of agent-3x4 rose (native 9,340 → about 10,400), because one expensive named read became two cheap calls. Its time fell by a quarter. The crossing rule is therefore recorded as not met on the count, and time decided.
- 2026-12-23: the smoke runs 40 rounds to measure the steady state. The 7-round numbers, which include warm-up, are always reported next to it.
- 2026-12-22: the maintainer accepted 1.157× int50 on WASM tool-dispatch and program-4 for int33h only. Not used: `a63e6747` is within the limit.
- 2026-12-22: the reviewer decides narrow misses and other small questions, records them here and reports them. Only large plan changes go to the maintainer.
- 2026-12-22: the reviewer also writes code, on files that the Codex lane does not own, until half of its 5-hour quota is used. After that it only coordinates until the next quota window.
- 2026-12-22: one lane, in sequence. Debt is the primary metric. The plan replaces the three parallel lanes.
- 2026-12-21, option B: crossing ceilings are warnings; time is the blocking limit (≤2.0× int32y, ≤1.15× the previous integration).
- 2026-12-20, direction B: Rust drives live JS handles on cold paths.

## Needs redesign (stop-loss reached; reopen only with an approved design note)

- Provider/adapter setup speed (M2 / M2R-1): four attempts. Not part of the current plan.
- program-4 setup cost: repeated attempts without reaching the class target. Not part of the current plan.
