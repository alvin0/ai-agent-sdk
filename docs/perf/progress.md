# Migration progress log

One short block per chunk or integration, about 15 lines: the `scripts/perf/slice-report.mjs` output, the gate table and links. Details are in [slices/](slices/). The full history up to 2026-12-21 is in [archive/progress-to-2026-12-21.md](archive/progress-to-2026-12-21.md), with the [wire](archive/progress-wire.md) and [runtime](archive/progress-runtime.md) logs alongside it.

## The whole comparison with 0.1.19 on a release build, upgrade guide (2027-01-02)

- **Build:** release build of `7dcb6b26`, native and WebAssembly, in folders outside the repository.
- **Equal:** exports and types, stored data in both directions (the new version reads 0.1.19 and the reverse), the unchanged tests of 0.1.19 on both backends (5,185 pass, the 46 known failures, no new one), Jest, Vitest, Bun, Deno, worker threads, esbuild, Next.js, random requests and replies of the providers, MCP, skills, hooks, instructions, decisions and embeddings. 1,600 random runs differ in the documented cases and in the second row below only.
- **Two new differences since `626ca4f4`,** both in [upgrade-check-0.1.19.md](upgrade-check-0.1.19.md#open-faults) and not corrected yet: `step-end` arrives behind `beforeStep` from the second step on in a session of a runtime agent with `lifecycleHooks`, and the error of a compaction that does not shrink the context is a `TypeError` instead of an `Error`. The suites did not show them, the specs of the fix have to.
- **A third one on WebAssembly only,** older than `626ca4f4`: a number beyond the range of a double in the arguments of an earlier tool call reaches Anthropic and Gemini as the model wrote it, 0.1.19 and the native add-on send `null`. Found by running all 89 scripts and the random comparisons on WebAssembly as well. Everything else is the same there as on the add-on.
- **Equal too:** the new core with the published companions of 0.1.19, and Node 22.18.
- **Missing in the list until now, unchanged since December:** malformed provider events, a connection that breaks behind the last event, pieces of a stream that arrive next to an abort, sandbox entries without `access`, tools without a description in code mode.
- **Next.js:** Turbopack does not find the native add-on without `serverExternalPackages` and uses WebAssembly.
- **Documents:** draft of the [upgrade guide](../upgrading-to-rust-core.md), CHANGELOG, new numbers for size and start.

## Structured output, provider options and modalities are complete for Rust applications (2027-01-02)

- **Range:** the commit after `bb93c17b`. Core ABI stays 1065. Matrix: 72 → 75 done (`structured`, `provider-options`, `modalities`), 46 → 43 partial. Business modules in `js_glue`: 15, no module left the list with this commit. 0 open faults.
- **Shared with the core now:** the error of a parser that does not return plain JSON, the message of a run that failed or was stopped by a hook, and the order of the checks of a list of capabilities. These modules were not counted as business before.
- **New for Rust applications:** structured output with a schema and a parser of its own, for a session, for `run_turn` and for `run_agent` (`RuntimeSchema`), names of modalities that the SDK does not know and that a provider declares, and the options of a provider in the context of an observer.
- **Checks of the lane:** 680 tests of the Rust consumer, 349 of the CI job "Rust (default)", 235 comparisons on 0.1.19 in 31 files, 3,147 native tests in 530 files. WASM runs on GitHub.

## Code mode is decided in the core and complete for Rust applications (2027-01-02)

- **Range:** the commit after `2cdde8ab`. Core ABI 1064 → 1065. Business modules in `js_glue`: 19 → 15. Matrix: 71 → 72 done (`code`), 47 → 46 partial. 0 open faults.
- **Moved to the core:** which settings of code mode apply when the application and the session both give some, when a session asks for more than the application allows, which tools a program may call and which stay hidden, and when two programs collide. The modules `agent/code_mode`, `code_mode/resolve`, `program_exposure` and `program_grant` are counted as compatibility since this commit, they read the live objects and tools of the caller.
- **Corrected:** direct calls with programs read a tool registry of the application as often and in the order of 0.1.19 again.
- **New for Rust applications:** an executor for the whole runtime that an agent takes over (`RuntimeBuilder::code_mode`, `AgentBuilder::use_runtime_code_mode`), its id and its close, and notices when a program waits.
- **Checks of the lane:** 678 tests of the Rust consumer, 349 of the CI job "Rust (default)", 554 comparisons on 0.1.19 in 103 files, 5,427 native tests in 673 files, 4,515 WASM tests in 358 files.
- **CI of `2cdde8ab`:** green, all 33 jobs.

## Hooks are complete for Rust applications, two faults are corrected (2027-01-02)

- **Range:** the commit after `7baf0c05`. Core ABI 1063 → 1064. Business modules in `js_glue`: 21 → 19. Matrix: 69 → 71 done (`hooks`, `lifecycle`), 49 → 47 partial.
- **Corrected:** a late answer of a hook in the background reaches the next call of the same session, no matter if that is a run or a direct call. The event `hook-system-message` of a team worker names the worker again.
- **Moved to the core:** the order in which the results of a step are published, when a run is refused and with which kind of error, how long the accounting stays open, and which text a failed tool gets. `run_effects/engine/publication.rs` and `agent/tool_errors.rs` are counted as compatibility since this commit, they hold the thrown objects of the caller.
- **New for Rust applications:** ids for hooks, the worker behind a hook message, the failure of a model in `on_turn_end`, and hooks for tasks and sub-agents.
- **Open faults:** 2 → 1. New is a small one: direct calls with programs read a tool registry of the application more often and in another order than 0.1.19, the model sees the same tools. It is corrected with the part about code mode, see the [open faults](upgrade-check-0.1.19.md#open-faults).
- **Checks of the lane:** 676 tests of the Rust consumer, 349 of the CI job "Rust (default)", 721 comparisons on 0.1.19 in 145 files, 4,146 native tests in 589 files, 3,391 WASM tests in 316 files.
- **CI of `dd9fe160`:** green, all 33 jobs.

## Direct calls and the tool catalog are complete for Rust applications (2027-01-02)

- **Range:** the commit after `dd9fe160`. Core ABI stays 1063. Business modules in `js_glue`: 22 → 21. Matrix: 66 → 69 done (`direct`, `tools-choice`, `catalog`), 52 → 49 partial.
- **Moved to the core:** the order of tools, skills, controls and provider programs in the request of a team lead, for both hosts from one place. Also the order of the checks of a tool definition, the check of a filter for unknown names, and the codes of a failed tool source. `run_effects/engine/input.rs` is counted as compatibility since this commit, it reads the schemas.
- **New for Rust applications:** a tool registry that changes while the application runs (`ToolRegistry`), filtered views, tool sources with a snapshot for each run (`ToolSource`), and the same tool selection and steering in `run_turn` and `run_agent`.
- **Open faults:** 1 → 2. New is the late answer of a hook in the background: in 0.1.19 all calls of a session share it, here it only reaches a call with the same scope. It was found by reading the correction before it, and confirmed by runs on both versions. Both rows are corrected with the part about hooks, see the [open faults](upgrade-check-0.1.19.md#open-faults).
- **Checks of the lane:** 674 tests of the Rust consumer, 349 of the CI job "Rust (default)", 368 comparisons on 0.1.19 in 72 files, 3,800 native tests in 548 files. WASM runs on GitHub.

## Direct calls run the hooks of a given scope again (2027-01-02)

- **Range:** the commit after `d23fe238`. Core ABI 1062 → 1063. This is a correction, the numbers of the migration stay as they are (22 business modules, 66 done, 52 partial).
- **The fault:** `runTurn` and `runAgent` took only hooks that were given directly (`lifecycleHooks`). A `lifecycleScope` was ignored since the direct calls moved to Rust. A `PreToolUse` hook of such a scope could not refuse a tool.
- **The correction:** the core registers the hooks of the scope for the call. An answer of a hook in the background that comes after the call reaches the next call with the same scope, once.
- **New for Rust applications:** a direct call can use the hooks of a session (`Session::lifecycle_scope`, `SessionBuilder::lifecycle_scope`).
- **Open faults:** 1. The lifecycle scope is corrected. New is the event `hook-system-message` of a team worker, it lacks `agentId` and `agentType`, see the [open faults](upgrade-check-0.1.19.md#open-faults).
- **Still to compare:** in 0.1.19 all scopes of a session share one list of late answers. Whether a late answer also passes between a direct call and the session itself is checked with the part about hooks.
- **Checks of the lane:** 672 tests of the Rust consumer, 349 of the CI job "Rust (default)", 618 comparisons on 0.1.19 in 130 files, 3,817 native tests in 571 files, 2,967 WASM tests in 289 files.
- **CI of `d23fe238`:** green, all 33 jobs.

## Definitions and sessions are complete for Rust applications (2027-01-02)

- **Range:** the commit after `31f0c549`. Core ABI stays 1062. Business modules in `js_glue`: 24 → 22. Matrix: 64 → 66 done (`definition`, `session`), 54 → 52 partial.
- **Moved to the core:** when the skill tools are reserved, which names count together in a check for duplicates, in which order the checks run, and the code and the position of a conflict. `composition_helpers/identity.rs` is counted as compatibility since this commit, it reads the live objects in the order of 0.1.19.
- **Not moved in this commit:** the other module that leaves the list, `composition/session_config.rs`. Its decisions went to the core earlier (`f142e4d3`). What was left were three helpers that call a hook or copy properties, one of them is deleted now.
- **New for Rust applications:** an agent bound to a runtime (`RuntimeAgent`), sending a message into a run from another task (`RunHandle::inject`), own message ids, the last outcome of a session, answering waiting messages (`run_pending`), and reading the active settings of a session.
- **Two names stay without a Rust counterpart, with a test each:** the role of an input (always the user) and `observeRoundBoundary` (the run does this itself while it advances).
- **Open faults:** 0 → 1. `runTurn` and `runAgent` ignore a given `lifecycleScope`, so its hooks do not run, see the [open faults](upgrade-check-0.1.19.md#open-faults). No earlier comparison used this option. The fix is the next part.
- **Checks of the lane:** 669 tests of the Rust consumer, 349 of the CI job "Rust (default)", 803 comparisons on 0.1.19 in 165 files, 3,820 native tests in 580 files. WASM runs on GitHub.
- **CI of `31f0c549`:** green, all 33 jobs.

## Context, instructions, estimation and changed copies are complete for Rust applications (2027-01-02)

- **Range:** the commit after `f67514f8`. Core ABI stays 1062. Business modules in `js_glue`: 25 → 24. Matrix: 60 → 64 done (`context`, `instructions`, `estimation`, `copy`), 58 → 54 partial. 0 open faults. Area 3 of the order of 2027-01-02 is complete.
- **Moved to the core:** which value of a changed copy replaces the one of the original, which fields of the compaction settings are inherited, when a definition reserves the skill tools, and whether the time limit of a tool is valid. `definition_host.rs` is counted as compatibility since this commit, it reads the live objects of the caller in the order of 0.1.19.
- **New for Rust applications:** context sections as defaults of a definition, additional instructions for one run, project instructions with global files, own path hooks and callbacks, the helpers that find and render instruction files, a copy of a definition with other tools, skills or sections, and estimates that name the model call, also for failed calls and summaries.
- **Checks of the lane:** 663 tests of the Rust consumer, 349 of the CI job "Rust (default)", 318 comparisons on 0.1.19 in 38 files, 2,656 native tests in 473 files with all upgrade specs. WASM runs on GitHub.
- **CI of `f67514f8`:** green, all 33 jobs.

## Task memory and its stores are complete for Rust applications (2027-01-02)

- **Range:** the commit after `2e12707f`. Core ABI stays 1062. Business modules in `js_glue`: 27 → 25. Matrix: 58 → 60 done (`memory`, `store`), 60 → 58 partial. 0 open faults.
- **Moved to the core:** whether a stored snapshot is accepted, what counts as the objective of a session, which message of a changed history takes its place, which memory text goes into a request, and how a load or a write ends in the report. `memory_host.rs` and `session_memory.rs` are counted as compatibility since this commit, they read the live objects of the caller.
- **New for Rust applications:** a memory of its own that several sessions share (`AgentMemory`), restoring from a snapshot, error codes, stores with a name and a scope (`define_memory_store`, `MemoryBinding`), time limits and cancellation for loads and writes, and a choice for two workers that write to the same store: reject, warn or allow.
- **Checks of the lane:** 659 tests of the Rust consumer, 349 of the CI job "Rust (default)", 839 comparisons on 0.1.19 in 200 files, 5,392 native tests in 683 files. WASM runs on GitHub.
- **CI of `2e12707f`:** green, all 33 jobs.

## The summary of a long history is decided in the core (2027-01-02)

- **Range:** the commit after `27ca0e06`. Core ABI stays 1062. Business modules in `js_glue`: 34 → 27. Matrix: 56 → 58 done (`standalone-compactor`, `optimize`), 62 → 60 partial. 0 open faults.
- **Moved to the core:** what goes into a summary request and where long text is cut, which model writes the summary and with which instruction, when a summary counts as failed, when a context budget is asked again, when skills are discovered before a summary, and the error after a time limit. The binding still reads the live objects of the caller and cuts JavaScript strings at the places that the core gives.
- **The seven modules:** `compaction_errors`, `compaction_windows` with `content` and `prune` are counted as compatibility, `compactor`, `compaction_summary` and `session/flow/compaction` as runtime since this commit.
- **New for Rust applications:** a single summary with another provider, model, system text, tools or output reserve (`ContextCompactor::request`), and an optimizer that can be used again after a session is restored.
- **Checks of the lane:** 654 tests of the Rust consumer, 349 of the CI job "Rust (default)", 421 comparisons on 0.1.19, 3,278 native tests in 573 files. WASM runs on GitHub.
- **CI of `27ca0e06`:** green, all 33 jobs.

## Reports and an own cost recording work in Rust, the area budget and usage is done (2027-01-02)

- **Range:** the commit after `85c31ef9`. Core ABI 1061 → 1062. Matrix: 55 → 56 done (`reports`, 90 names), 63 → 62 partial. Business modules in `js_glue` stay at 34. 0 open faults.
- **Corrected:** the two rows about `RunAccountingPort`, and a third difference of the same area: the approval of a tool was not recorded as an operation.
- **Moved to the core:** which callback of an application counts as a hook of the run, whether a failed turn makes its hook fail, and how an approval ends in the record (`run_engine/host_plan/accounting.rs`).
- **New for Rust applications:** `RunAccountingPort` as a trait, complete records of a run, a model call and its operations, the terminal record, and the state of its delivery. Events for the public carry a usage bill or a public error and never the report, so `withoutRunReport` has no counterpart.
- **Checks of the lane:** 649 tests of the Rust consumer, 349 of the CI job "Rust (default)", 565 comparisons on 0.1.19, 4,137 native tests in 594 files on the optimized build, 3,255 of 3,256 WASM tests. The remaining WASM test loaded an add-on with the previous ABI and passes with the new one.
- **CI of `85c31ef9`:** green, all 33 jobs.

## All limits of a run work in Rust, two differences are corrected (2027-01-02)

- **Range:** the commit after `a84e961c`. Core ABI stays 1061. Matrix: 54 → 55 done (`limits`, 89 names), 64 → 63 partial. Business modules in `js_glue` stay at 34.
- **Corrected:** the two rows of this morning, the size limit of a request and the second error after an idle model stream.
- **Open faults: 2, both new** and both for applications that bring their own cost recording (`RunAccountingPort`). A stop that the recording asked for before the run is ignored, and a successful `onTurnEnd` hook is recorded as failed when the recording stops the turn. They were run on 0.1.19 and on this branch and are corrected with the next part (reports).
- **New for Rust applications:** a limit for the bytes of a request, removal of a single inherited limit (`automatic_limit`), a review of the final answer with chosen tools (`finalize`), reminders before the tool budget ends, and a wait for the cleanup of a model stream that is ended early (30 seconds, can be changed).
- **Deliberate difference of the Rust API:** there is no time limit for the cleanup of a stopped tool. Rust drops the tool before the result is published, so nothing is left to wait for. Tests show it for a time limit and for a cancelled run.
- **Checks of the lane:** 645 tests of the Rust consumer, 349 tests of the CI job "Rust (default)", 416 comparisons on 0.1.19, native debug 3,013 of 3,016. The failures are in two files that were too slow there (`image-retention`, `multi-agent-bench`), both pass on the optimized build with unchanged limits. WASM runs on GitHub.
- **CI of `a84e961c`:** green, all 33 jobs.

## Usage, the reserve for the final answer and context budgets are counted in the core (2027-01-02)

- **Range:** the commit after `9c6de748`. Core ABI stays 1061. Business modules in `js_glue`: 37 → 34. Matrix: 52 → 54 done (`usage`, `repetition`), 66 → 64 partial. 2 open faults, both belong to the next part (limits).
- **Moved to the core:** the most expensive request so far and the reserve for a final answer, whether an error makes the usage of a run unusable, the sum over text blocks, which context window and output reserve count, when a context budget has no limit, and the name of a skill source in a diagnostic. The copies in the binding are removed. `report_budget.rs`, `ledger_usage.rs` and `agent_helpers/budget.rs` are counted as compatibility since this commit, they read the objects of the caller.
- **New for Rust applications:** each attempt of a model call has its id, times, state, HTTP status, request id of the provider, first output and a cleaned error. Totals can be built from such records (`UsageSummary::aggregate`). A tool can be exempt from the budget, and a reused tool result names the call it came from.
- **Checks of the lane:** 639 tests of the Rust consumer, the 349 tests of the CI job "Rust (default)", 380 comparisons on 0.1.19, native debug 3,247 of 3,249. The two others were too slow there (`decision-adversarial`, `final-review-money-edges`) and pass on the optimized build with unchanged limits. WASM runs on GitHub.

## Two new differences from 0.1.19 and a green CI run (2027-01-02)

- **CI:** run 53242889714 on `6395450f` is green, all 33 jobs. It covers the corrections of the test runner, the retry part and the failover part.
- **Open faults:** 0 → 2, both confirmed by runs on 0.1.19 and on this branch. A request that is exactly as large as `maxModelRequestBytes` is refused, because the abort signal counts with 12 bytes. After `modelIdleTimeoutMs` ends a model stream, the report lacks a second error for the model call. Both are in the table of the [open faults](upgrade-check-0.1.19.md#open-faults) and are corrected with the part about limits.
- **How they were found:** the migration of the limits recorded 0.1.19 again at its exact boundaries. The earlier tests used limits far above or far below the size of the request.

## Failover between providers is planned in the core (2027-01-02)

- **Range:** the commit after `47d74a03`. Core ABI stays 1061. Business modules in `js_glue`: 40 → 37. Matrix: 49 → 52 done (`failover`, `override-model`, `effort`), 69 → 66 partial. 0 open faults.
- **Moved to the core:** which member of a failover group is asked next, whether an empty model list counts as an answer, which failure is reported at the end, which id, route and default a member gets, the order of cleanup, the defaults and the size limit of resolved model metadata, and when the replay data of another provider is removed. The binding still reads the objects of the caller, calls them and builds their errors. `composition/failover.rs` and `model_metadata.rs` are counted as compatibility and `failover/discovery.rs` as runtime since this commit.
- **New for Rust applications:** a failover provider from several plugins (`FailoverProvider`), lists and lookups of models through a group, a run that names only a provider and gets its default model (`Run::with_provider`), and a cleanup report for each provider when a runtime closes.
- **Checks of the lane:** 637 tests of the Rust consumer, the 349 tests of the CI job "Rust (default)", 39 comparisons on 0.1.19, native debug 4,241 of 4,243. The two others were too slow there (`image-retention`, `run-event-buffer`) and pass on the optimized build with unchanged limits. WASM runs on GitHub.
- **CI of `47d74a03`:** all test shards, `test-static` and both upgrade jobs are green. Three Rust jobs are red with one test, whose own host did not know a renamed internal call of the retry part. That test is corrected here, its recorded results are unchanged.

## The static check of CI accepts the test runner again (2027-01-02)

- **Range:** the commit after `56460f13`. One type annotation in a script of the test runner, no product code. Counts are unchanged: 40 business modules, 49 rows done, 69 partial, 0 open faults.
- **CI of `71188ff3`:** the job `test-static` is red, TypeScript needs a named type for the exported sequencer. That run was replaced by the next push before its test shards had finished.
- **Rule since today:** a change of a script, a test or a workflow is checked with the commands of `test-static` as they stand in `ci.yml`. Both red runs of this morning came from a check that was narrower than the job.

## When a failed model call is tried again is decided in the core (2027-01-02)

- **Range:** the commit after `71188ff3`. Core ABI 1060 → 1061. Business modules in `js_glue`: 42 → 40. Matrix: 48 → 49 done (`retry`), 70 → 69 partial. 0 open faults.
- **Moved to the core:** whether a call ends as aborted or failed or is tried again, the number of the next attempt, and whether the wait comes from the provider or from the own backoff (`composition/retry/schedule.rs`, `execution/retry.rs`). The binding still reads the policy object of the caller, asks its random source and waits. `retry_policy.rs` is counted as compatibility since this commit.
- **Removed:** `stream_admission.rs` with its generated class. It was used by tests only, not by the SDK, and was never exported. The tests use the tracker of the core now.
- **New for Rust applications:** a validated policy can be read (`RetryPolicy::resolve`), a wait can be observed before the `on_retry` callback (`on_provider_retry`), cleanup of a failed attempt has a time limit of 30 seconds that can be changed (`teardown_timeout`), a model stream can bring its own cleanup, and the old date forms of `Retry-After` are read.
- **Checks of the lane:** 630 tests of the Rust consumer, 161 comparisons on 0.1.19 in 23 files, 2,835 native and 1,532 WASM tests of the upgrade and protocol suites. The complete suites run on GitHub.

## The list of lost test files respects the shards of CI (2027-01-02)

- **Range:** the commit after `03931d88`. Only two scripts of the test runner change, no product code. Counts are unchanged: 42 business modules, 48 rows done, 70 partial, 0 open faults.
- **CI of `03931d88` is red in eight jobs for this reason.** No test failed in them. The new list of files without a result compared with all four shards, so every job named the files of the other three. It was tried without shards only. Both upgrade jobs are green.
- **Correction:** the list is taken from the selection of the shard, before a worker starts. A worker that ends before its setup is still named.
- **Checks of the lane:** shards 1/4 and 4/4 on native and WASM end without an error. A worker that is killed on purpose inside a shard makes the run red and names only its own file.
- **The ended worker on `bcf392a9`:** still not reproduced. The seven files that can have been lost ran 30 times with the WASM build of CI, Node 22.18.0 and four CPUs: 6,720 tests passed, no worker ended, nothing was stopped for memory.

## The last three confirmed differences from 0.1.19 are corrected (2027-01-02)

- **Range:** the commit after `081b178a`. Core ABI stays 1060. Rows of the [open faults](upgrade-check-0.1.19.md#open-faults): 3 → 0. Business modules in `js_glue` stay at 42, the matrix at 48 done and 70 partial.
- **Budget warnings (F03):** when two warnings belong to one step and a `Notification` hook asks to stop at the first, the second one is delivered before the stop.
- **`afterToolBatch` (F04):** a message from `inject()` waits until the interceptor is finished. What the interceptor adds to the history itself comes first.
- **Images with an unknown `detail` (F05):** their size is unknown, and that no longer counts as "fits". The history is summarized first. The automatic summary and the standalone compactor use one rule.
- **The red job of `bcf392a9`:** not explained. The complete set passes on a new WASM build with Node 22.18.0 and 24.13.0 (1,403 tests in 381 files each), no worker ended and nothing was stopped for memory. It is the only run of about 27 with an ended worker. From now on the job names every file without a result, with the signal and the fatal report of Node, and stays red.
- **Checks of the lane:** 622 tests of the Rust consumer, 193 comparisons on 0.1.19 in 24 files, 1,537 native tests in 398 files.

## The four model protocols are complete for Rust applications (2027-01-02)

- **Range:** the commit after `bcf392a9`. Core ABI stays 1060. Matrix: 44 → 48 done (`responses`, `chat`, `anthropic-wire`, `gemini-wire`), 74 → 70 partial. Business modules in `js_glue` stay at 42. 3 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`ai_agent_sdk::wire`:** a Rust application can build a request for each protocol and read a recorded stream without an HTTP model. The translation is the one that the HTTP models and the binding use, there is no second one. Every public type of the four TypeScript packages has a counterpart.
- **Checks of the lane:** 620 tests of the Rust consumer, 855 comparisons on 0.1.19 in 170 files. Native on the debug build: 7,427 of 7,433 in 879 files. The six others were too slow there and pass on the optimized build with unchanged limits (59 tests in five files). WASM runs on GitHub.
- **Open from the run before this commit:** on `bcf392a9` the job "Root tests (wasm, upgrade)" is red. 1,377 tests passed, and one worker process of Vitest ended without a result for its file. The cause is being looked for.
- **New order of the owner since 08:02:** the red job and the three open faults first. Then retry and failover, budget and usage, context and memory, the agent run, providers, observation and protocols, and the rest.

## The layers of an HTTP request have one owner (2027-01-02)

- **Range:** the commit after `ddfc94e7`. Core ABI stays 1060. Business modules in `js_glue`: 44 → 42. The matrix stays at 44 done and 74 partial. 3 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`http_surface_merge` and `http_surface_data` left the business modules.** Route, model and agent values are applied in one order, for headers and for the body. `null` removes a field, objects are merged, everything else replaces. The limits of a body from a custom protocol, the error for a body that is too large and the larger limit for events with images come from the core too.
- **New in the Rust API:** `base_headers`, `query` and `body` of a provider, `headers` and `body` of a model in its catalog, `WireRequest::runtime_json`. A request of a Rust application with the native image tool now gets the larger limit for events by itself, as in TypeScript.
- **Checks of the lane:** 612 tests of the Rust consumer, 458 comparisons on 0.1.19 in 114 files. Native on the debug build: 5,039 pass, two tests with images were too slow there and pass on the optimized build with unchanged limits. WASM runs on GitHub.
- **Left in the area:** query and headers as functions, the remaining options of the protocols, other transports, discovery inside the named providers.

## Lists of models and the choice of the OpenAI protocol have one owner (2027-01-02)

- **Range:** the commit after `fdd3a45e`. Core ABI stays 1060. Business modules in `js_glue`: 47 → 44. The matrix stays at 44 done and 74 partial. 3 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected first:** once the write of an application's credential store has started, it goes on to its end, also when the caller leaves during a renewal or a sign-in. The signal is still handed over and the store may refuse. As in 0.1.19 a cancelled renewal does not block the next one, the revision decides which write wins. Two tests failed before and pass now.
- **`catalog`, `field_fallback` and `generation/dual` left the business modules.** When a list of models is fresh, when an older one may be used, how long the SDK waits after a failure, and who asks the service when several callers wait are decided in `provider_http/discovery.rs`. The retry without an optional field and the choice between Responses and Chat Completions are decided in the core as well. The binding and Rust applications use the same code.
- **New in the Rust API:** `ProviderCatalog` with `CatalogPolicy`, `FieldFallbackAdapter`, `OpenAiDualApiAdapter` for models on both protocols.
- **Checks of the lane:** 610 tests of the Rust consumer, 89 comparisons on 0.1.19 in 25 files, 2,210 native tests in 432 files. WASM runs on GitHub.
- **Left in the area:** default headers, query and body of an HTTP provider, other transports, discovery inside the named providers.

## Rust applications can bring their own credential store (2027-01-02)

- **Range:** the commit after `c000393a`. Core ABI stays 1060. Business modules in `js_glue`: 48 → 47. The matrix stays at 44 done and 74 partial. 3 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`CredentialStore`:** an application supplies an id, a label, a read and a write that checks the revision. Codex, Copilot and Antigravity take such a store with `with_store`, and it goes through the same plan for sign-in and renewal as a file. `AntigravityMemoryStore` keeps a login in memory only.
- **`antigravity_auth` left the business modules.** Revisions, the refusal of an old writer and the key under which renewals of one login wait for each other come from the core.
- **A cancelled renewal** hands the cancelled signal to the store, as 0.1.19 does. The store decides whether it still writes.
- **To correct in the next part:** when the caller leaves during a renewal, the write of an application store is polled once and then dropped. A store that ignores the signal and needs more than one step would lose the renewed login. Files are not concerned, their write always finishes.
- **Checks of the lane:** 604 tests of the Rust consumer, 98 comparisons on 0.1.19 in 27 files. Native on the debug build: 2,187 of 2,189 in 443 files, the two others were 0.1 seconds over their limit of 30 seconds and pass on the optimized build. WASM runs on GitHub.
- **Left in the rows:** authentication that depends on the request and telemetry of credentials, usage, images and remote models of Codex, the remote catalogs of Copilot and Antigravity.

## Logins and replies of services have one owner (2027-01-02)

- **Range:** the commit after `6ff0d432`. Core ABI 1059 → 1060. Business modules in `js_glue`: 51 → 48. The matrix stays at 44 done and 74 partial. Rows of the [open faults](upgrade-check-0.1.19.md#open-faults): 14 → 3.
- **One reader for the replies of services** (`service_reply.rs`): logins, refresh, claims, lists of models, embeddings, decisions and the events of Antigravity. A field that the SDK does not use is checked as JSON and skipped at any depth. The rules for the fields that it uses are unchanged. This closes nine rows.
- **A caller with its own decoder** (`transportJson`) gets the whole body, also when it is deeper than the native reader takes. This is the reason for the new ABI.
- **Gemini sends deep tool arguments again,** with the code that Anthropic already used.
- **The lock of the Codex credentials:** when the limit of 30 seconds ends while the lock file is being opened, the file is closed and removed before the error is given.
- **`codex_oauth`, `copilot_flow` and `copilot_oauth` left the business modules.** The order of a sign-in, when a token is renewed and when a cached token is dropped are decided in the core, and both the binding and Rust applications use that code.
- **Checks of the lane:** 600 tests of the Rust consumer, 251 comparisons on 0.1.19 in 52 files, WASM 3,745 in 548 files. Native on the debug build: 3,739 of 3,745. One of the six was an error in the new lock test, one loaded an older WASM file, four were too slow for their limits on this build. All pass on the optimized build with unchanged limits (78 tests in 7 files).
- **Left in the area:** stores of an application, catalogs, failover, and the rows of the providers.

## The feature `skills` is complete for Rust applications (2027-01-02)

- **Range:** the commit after `fa1d0b30`. Core ABI stays 1059. Matrix: 43 → 44 done, 75 → 74 partial. Business modules in `js_glue` stay at 51. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left. Batch 2 of the plan is finished: 65 → 51 modules.
- **Agents and sessions take skills:** `AgentBuilder` and `SessionBuilder` accept inline skills, providers and plugins, an allowlist, limits and a working directory. The three tools for the model and the list in the system prompt are installed without further code.
- **A snapshot holds the active skills.** It has names and references, no instructions or files. On restore the owner of every reference is checked before the first request, and the order and the error texts are those of TypeScript (`skill/prepare.rs`, used by both).
- **`InstructionsLoaded` comes once per skill and session,** after the hook of the application for a batch and before `PostToolBatch`.
- **A provider that never answers** cannot hold a run that is cancelled, and a run that is polled again keeps its work.
- **Checks of the lane:** 593 tests of the Rust consumer, 57 comparisons on 0.1.19, 2,199 native tests in 422 files. WASM runs on GitHub.
- **Left for batch 4:** reusable scopes for hooks, the logger of `BeforeStep`, details of the end of a turn. **For batch 5:** the state of a team in a snapshot.

## The catalog of skills has one owner (2027-01-02)

- **Range:** the commit after `0a12b627`. Core ABI stays 1059. Business modules in `js_glue`: 58 → 51. The matrix stays at 43 done and 75 partial. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Seven modules left the business modules:** the catalog, its discovery, lookup and entries, the definition of a provider and the comparison of revisions. Loading, activating, reading and restoring a skill is one sequence in the core (`skill/flow.rs`), and both the binding and Rust applications drive it. Which provider owns a reference, when a candidate is rejected and when a loaded skill is out of date are decided there.
- **New in the Rust API:** `SkillCatalog::builder` with providers that an application writes itself (`SkillProvider`, and `SkillProviderPlugin` for references that can be restored in another session), an allowlist, limits, strict candidates, diagnostics, cancellation, refresh and search.
- **A provider may ask the same catalog again:** no lock is held while the code of an application runs, a test covers it.
- **Checks of the lane:** 590 tests of the Rust consumer, 52 comparisons on 0.1.19, 2,138 native tests in 415 files. WASM runs on GitHub.
- **Left in the area:** sessions, hooks, snapshots and the options of an agent. They close the row `skills`.
- **Correction:** the entry about the definition of a skill said that a Rust catalog keeps the order in which skills were given. It lists them by id, as TypeScript does.

## The skill tools of the model have one owner (2027-01-02)

- **Range:** the commit after `603bdb9b`. Core ABI stays 1059. Business modules in `js_glue`: 61 → 58. The matrix stays at 43 done and 75 partial. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`skill_tools`, `definitions` and `resource` left the business modules.** The schemas of `load_skill`, `search_skill_resources` and `read_skill_resource`, who may load a skill, which skill must be active, the limits of a read and the text for the model come from the core. Four copies of error messages and all schemas in the binding are deleted.
- **New in the Rust API:** `SkillTools` gives an agent the three tools over a catalog, `AgentSkillOptions` holds the limits, `Skill::render` gives the text for the model.
- **Checks of the lane:** 585 tests of the Rust consumer, 51 comparisons on 0.1.19 in 18 files, 2,137 native tests in 414 files. WASM runs on GitHub.
- **Left in the area:** seven modules of the catalog and the providers, then sessions and the options of an agent.

## The definition of a skill has one owner (2027-01-02)

- **Range:** the commit after `31483a9d`. Core ABI stays 1059. Business modules in `js_glue`: 64 → 61. The matrix stays at 43 done and 75 partial, no row is complete with this part. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`skill_definition`, `facts` and `manifest` left the business modules.** Default values, limits, the reasons for a rejected candidate, the message about a full catalog and the order of declared and embedded resources come from the core. A skill of a Rust application goes through the same code as `defineSkill`.
- **Three differences of the Rust API are corrected:** the instructions of a skill count for the size of the catalog, skills are listed by id, and resources are ordered as in TypeScript.
- **New in the Rust API:** the location for relative resources, declared resources with sizes, metadata, origin and invocation of a skill, and the public checks of ids and paths.
- **Time limits of managed teams:** `spawn_agents`, `close_agent` and `wait_agents` have the same limit as in 0.1.19 again.
- **Checks of the lane:** 583 tests of the Rust consumer, 246 comparisons on 0.1.19, native 2,979 of 2,981. The two others are tests with a time limit that were too slow on the debug build, all 22 of their file passed on the optimized one. WASM runs on GitHub.

## The race in the deadline of `spawn_agent` is corrected (2027-01-02)

- **Range:** the commit after `95882aad`. Core ABI stays 1059, the matrix stays at 43 done and 75 partial, business modules at 64. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left, this one was never in the table.
- **Cause:** on this branch the tool `spawn_agent` had no deadline of its own, only the setup of the worker had one. The result was called a time limit only when the measured time had reached the limit, and a timer of JavaScript can fire slightly earlier. The part with the custom teams did not cause it, the fault is older.
- **Correction in the core:** the tool gets its deadline before the worker factory starts. The time limit, the expected text and the test are unchanged.
- **Evidence:** before, 8 of 200 runs without load gave the wrong error and 0 of 200 on 0.1.19. After, 400 of 400 are right, half of them under load.
- **Checks of the lane:** 579 tests of the Rust consumer, 2,281 native tests in 436 files, 214 comparisons on 0.1.19. WASM runs on GitHub.

## Skills from files are complete for Rust applications (2027-01-02)

- **Range:** the commit after `dd0fdce6`. Core ABI stays 1059. Matrix: 42 → 43 done (`skill-files`), 76 → 75 partial. Business modules in `js_glue`: 65 → 64. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **`agents/openai.yaml` is read by the Rust host.** Before, a skill with this file ended with an error in a Rust application. The reader is `yaml-rust2` 0.13.2, in `rust/host` only. The limits for nodes and depth, the refusal of aliases and the meaning of the policy are in the core, and both hosts use them. Only the text of the parser after "is invalid YAML: " can differ.
- **New in the Rust API:** discovery in a project from a directory up to the Git root, several roots with labels, limits, an observer for reads, cancellation, and a provider whose saved references are checked again at each load.
- **`skill_filesystem_provider/plugin` left the business modules:** the published fields and the first matching reference come from `FileCatalog`, the loops in the binding are deleted.
- **Checks of the lane:** 579 tests of the Rust consumer, 1,637 native tests and 93 of the skills family, 11 comparisons on 0.1.19, licences and dependency graph. WASM runs on GitHub.
- **Open from the run before this commit:** one test of `upgrade-team-settlement` failed on GitHub. When a worker factory hangs, two deadlines of the same length end together, and the lead once got `TOOL_FAILED` instead of `TOOL_TIMEOUT`. The cause is being looked for.

## The feature `team` is complete for Rust applications (2027-01-02)

- **Range:** the commit after `43b1e17f`. Core ABI 1058 → 1059. Matrix: 41 → 42 done, 77 → 76 partial. Business modules in `js_glue` stay at 65, 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Own implementations of an application, in both directions:** `TeamSessionPort` attaches a session of the application to an SDK team, `TeamPort` attaches an SDK session to a team of the application. SDK sessions implement the same trait, so the team knows one kind of member.
- **One reservation for a message:** the message is published only after the member has accepted it. A failed or abandoned delivery releases its place.
- **A member can be restored** from a snapshot with `DefinedAgentTeamMember::restore`.
- **Corrected for TypeScript applications** (on this branch only, never published): a custom team with `filterCatalog` could not inject a message, and a restored session ignored the filter.
- **Checks of the lane:** 574 tests of the Rust consumer, 153 comparisons on 0.1.19, 439 WASM tests of the core. Native: 1,691 of 1,692, the last one is over its time limit on the debug build and passed on the optimized one. The complete suites run on GitHub.

## No business module of teams is left in js_glue (2027-01-02)

- **Range:** the commit after `34d3f60c`. Core ABI 1057 → 1058. The matrix stays at 41 done and 77 partial. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left, none of them about teams.
- **The two last business modules of teams left `js_glue`,** `flow/join` and `team_control_plane`: 67 → 65. Which answer of the lead counts after a wake, who may cancel a group, the default access of a member, its instructions and the order of detachment and disposal are decided by the code that Rust applications use. The binding had its own copy of the prompt about routing, it is deleted.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - `sendMessage` with `wakeup` on a team of the runtime returns its receipt before the worker looks up its model. Closing the team at once prevents the lookup, as in 0.1.19.
  - The `SubagentStart` hook of an attached member sees the present prompt.
- **A wake needs no task of the runtime any more:** the sequence of a wake runs directly in the binding, 17 callbacks through a bridge are gone.
- **To measure at the next benchmark:** `run` of a team lead without `onEvent` creates its events again, as 0.1.19 does. Before, it skipped them.
- **Checks of the lane:** 572 tests of the Rust consumer with an empty `PATH`, 491 comparisons on 0.1.19, 3,628 native and 2,741 WASM tests. Three tests with a time limit were too slow on the debug build and passed on the optimized one.
- **Open in the row `team`:** members that an application implements itself. Work on it has begun.

## Teams: wakes, holds and the end of a group have one owner (2027-01-01)

- **Range:** the commit after `585ebf3f`. Core ABI stays 1057. The matrix stays at 41 done and 77 partial. 15 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Four business modules left `js_glue`:** `managed/control`, `managed/wait`, `team_work` and `team_work/lifecycle`. The order in which a group is cancelled and ended, a worker that is still being prepared, the controls of an ended team, the wake after a delivery, the cancellation of a wake and the detachment of a worker are decided by the same code for Rust applications and for the binding. The plans that only the binding used are gone.
- **New for Rust applications:** `mark_pending` holds the start of a member until the guard is dropped, `notify_steer` ends the present wait of a member as interrupted, and `detach` releases a worker or a linked peer by its name.
- **The count is 67, one more than before.** The check of the matrix now refuses evidence that only the binding uses. It found five modules outside the teams that had been counted as migrated too early: `run_effects/engine/input`, `ledger_usage`, `tool_errors`, `provider/open/host` and `skill_filesystem_provider/plugin`. They are business modules again and are due with their areas.
- **Checks of the lane:** 569 tests of the Rust consumer with an empty `PATH`, 357 comparisons on 0.1.19, 3,473 native and 2,411 WASM tests. Three tests with a time limit were too slow on the debug build and passed on the optimized one.

## Teams: bills of external runs, reserved waits (2027-01-01)

- **Range:** the commit after `ff1e0f94`. Core ABI stays 1057. The matrix has 41 rows done and 77 partial. 15 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **New for Rust applications, row `team-bills` is done:** `record_outcome_with_usage` takes the run id and the usage of a run that was made outside the team. The same run is reported once.
- **New for Rust applications:** `begin_wait` reserves a wait on other members until the returned guard is dropped, and a circle of waits is refused, together with the waits of the model. `when_idle` waits for one member without asking the lead for a summary.
- **Corrected for TypeScript applications** (on this branch only, never published): a worker factory that hangs gives `TOOL_TIMEOUT`, and an invalid worker name is refused first.
- **Business modules stay at 66.** The rules for owners, routes, reservations and team memory have one implementation now. The modules `managed/control` and `managed/wait` still count, because some of their new plans in the core are used by the binding only.
- **Checks of the lane:** 566 tests of the Rust consumer with an empty `PATH`, 265 comparisons on 0.1.19, 2,227 native and 1,129 WASM tests. One test with a time limit was too slow on the debug build and passed on the optimized one.

## No second request after an abort (2027-01-01)

- **Range:** the commit after `f6ded852`. Core ABI stays 1057, the matrix stays at 40 done and 78 partial, 66 business modules. 17 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - An embedding call that is aborted in the moment in which the wait before a retry ends sends no second request, and its error is `EMBEDDING_ABORTED` again. The request that was not sent is not counted.
  - An abort after an account was refused and before the backup account starts ends the call with the error of the refused account. The backup account gets no request.
- **New order of the work:** set by the maintainer, see [the plan](../plans/rust-parity.md#priorities-since-2026-12-31). Migration and parity come first, teams are next.
- **Speed:** the test with many empty chunks that was slow on a debug build takes 1.4 s on an optimized one, the build of `48e91c6c` took 1.7 s (medians of five alternating pairs).
- **Checks of the lane:** 562 tests of the Rust consumer with an empty `PATH`, 38 comparisons on 0.1.19, 2,488 native and 1,157 WASM tests.

## Deep data of MCP, A2A and stream events (2027-01-01)

- **Range:** the commit after `be0a9830`. Core ABI stays 1057, the matrix stays at 40 done and 78 partial. The two last rows of the first list of [open faults](upgrade-check-0.1.19.md#open-faults) are closed.
- **Corrected for TypeScript applications** (on this branch only, never published): results of MCP tools, data, answers, artifacts and metadata over A2A, and unknown fields in the stream events of Responses, Chat Completions, Anthropic and Gemini may be nested as deep as in 0.1.19. Compared up to 200 levels, on native and WASM.
- **Still different:** a native search or image block or a citation with 128 levels or more ends the stream with `MALFORMED_RESPONSE`. It is sent back to the provider later, so it must not be shortened in silence.
- **Rust:** MCP over HTTP and stdio and the A2A server read fewer than 128 levels. A deeper message gives an error that names the limit. Before, MCP skipped such a reply and waited for another one.
- **New open faults:** the notes of the reading of 0.1.19 were gone through again, and every point that had never been run was run. 19 more differences were confirmed and are in the table now. The most harmful ones: a second request after an abort, and a Codex login or refresh that fails because of a field that nobody reads.
- **Checks of the lane:** 561 tests of the Rust consumer with an empty `PATH`, 3,226 native and 2,008 WASM tests. Two tests with a time limit were too slow on the debug build and passed on the optimized one (image retention 1.9 s, empty chunks 1.4 s).

## Errors of a provider (2027-01-01)

- **Range:** the commit after `a1acf9f1`. Core ABI 1056 → 1057, the matrix stays at 40 done and 78 partial. 2 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left, both about values nested deeper than 128 levels.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - The attempt of a refused redirect keeps the request id of the provider, also when the application changes the headers while the body is released.
  - The attempt of an error whose message is above 2,048 bytes is recorded with the same code that the application reads.
  - The distance between two words in a text about the context window counts UTF-16 units, as in JavaScript. A text with many emoji in between is `INVALID_REQUEST` again.
- **Less duplicate logic:** the limits of an error are checked once, in the core and before the attempt ends. The Anthropic protocol had its own copy of the patterns for quota and context errors, it uses the shared ones now.
- **Rust:** `Host::fetch_with_evidence` is new and optional, a transport of the application needs no change.
- **Checks of the lane:** 555 tests of the Rust consumer with an empty `PATH`, 15 cases compared with 0.1.19, 3,613 native and 2,418 WASM tests.

## Small faults of providers, embeddings and the sandbox (2027-01-01)

- **Range:** the commit after `c154d7a7`. Core ABI 1055 → 1056, the matrix stays at 40 done and 78 partial. 3 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - `embedMany` whose signal is aborted while the cache answers for all inputs fails with `EMBEDDING_ABORTED`.
  - `sandboxSpawnOptions` and `terminateConfined` take the default for `null`. `confinedEnv` reads every iterable `allow`, for example a `Set`.
  - Copilot refuses `endpointOverrides` with `undefined` when the adapter is created, and uses its own cache for `tokenCache: null`. The cause of a failed token exchange is the error of the application itself.
  - The text of Antigravity tool arguments is the text that JavaScript writes: `{"1":true,"2":true,"n":1}`.
- **Rust:** a Rust application gets the same cancellation, defaults and argument text.
- **Checks of the lane:** 554 tests of the Rust consumer with an empty `PATH`, 2,638 native and 1,323 WASM tests.
- **CI of `c154d7a7`:** 33 of 33 jobs passed, which also covers `1aa3bee4` and `917a6d86`. The time guard for old images that failed in the debug build is not slower: 1,812 and 1,827 ms (median of five alternating pairs, optimized, `48e91c6c` and `c154d7a7`).

## Background hooks of a Rust team, and a probe that ended too early (2027-01-01)

- **Range:** the commit after `917a6d86`. Core ABI stays 1055, the matrix stays at 40 done and 78 partial. 8 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for Rust applications:** context that a background hook (`Hook::background`) returns for a worker of a team reaches the next model request of this worker. Before, a team never delivered it. Each worker has its own queue, another worker of the same template does not read it, and removing a worker cancels only its hooks. TypeScript applications were not affected, a new comparison with 0.1.19 covers the same case.
- **Red CI job of `1aa3bee4`:** one test of 1,339, case "wait" of `upgrade-team-wake-exit.spec.ts`. The cause was the test, not the SDK: it released a timer that the SDK keeps for the last milliseconds of a wait. Shown by letting the wait end 8 ms early: 3 of 3 failures with the old probe, none with the new one. Then 1,100 of 1,100 fresh processes passed on a loaded CPU, half of them on 0.1.19. The assertions are unchanged, nothing is repeated.
- **Checks of the lane:** 550 tests of the Rust consumer with an empty `PATH`. Native: 2,138 of 2,139 in the debug build, the other one (a time guard for old images, 11.2 s with a limit of 10 s) passed with the optimized build. WASM was run for the two specs of this part only.

## Progress and task board of a team (2027-01-01)

- **Range:** the commit after `1aa3bee4`. Core ABI stays 1055, the matrix stays at 40 done and 78 partial. 8 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams:
  - `progress_updates` with unknown or doubled targets, or with a wrong interval, stops the old schedule as in 0.1.19. The model reads `5000`, not `5000.0`.
  - `task_list` with `status: null` is an error, not a list of all tasks.
  - An unknown author on the board reads "unknown collaboration member". A task that a `TaskCreated` hook blocks fails with a plain `Error` with the code `LIFECYCLE_TASK_BLOCKED`.
- **Rust:** the same rules for Rust applications, the texts have one owner (`team/board_tools.rs`).
- **Checks of the lane:** 547 tests of the Rust consumer with an empty `PATH`, 644 WASM tests. Native: 1,856 of 1,858 in the debug build, the two others passed with the optimized build.

## Roles, programs and timers that held the process (2027-01-01)

- **Range:** the commit after `c5c3c616`. Core ABI 1054 → 1055, the matrix stays at 40 done and 78 partial. 9 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - A managed team with only `skills` in `workerSessionOptions` checks the inherited lead tools when it is created, as in 0.1.19. The workers get the lead tools and their own skills.
  - A role with `tools` gives a program of the worker options no grants. The program tool of the definition (`experimentalCodeMode`) stays available and can call only tools of the role.
  - A script that ends without `dispose()` exits at once instead of waiting for a limit. Five kinds of timers held the process: team messages, linked agents, `closeWorker`, progress and the duration of a tool. Measured in 15 child processes, the timers that 0.1.19 keeps are kept.
- **Origin of the timers:** team messages came with `96fc0037` of the same day, the other four are older parts of the migration.
- **Rust:** workers of a resident team can run a program and call tools from it (`ProgramSession`, `Team::start_member`). Before, only a plain session could. Role and grant decisions have one owner (`team/worker_launch.rs`).
- **Checks of the lane:** 544 tests of the Rust consumer with an empty `PATH`, 16 comparisons on 0.1.19, 2,892 native and 646 WASM tests.
- **CI:** `96fc0037` and `c5c3c616` passed with 33 of 33 jobs.

## An exporter no longer forgets to retry (2027-01-01)

- **Range:** the commit after `96fc0037`. Core ABI stays 1054, the matrix stays at 40 done and 78 partial, 11 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left (this fault was not in the table).
- **Corrected for TypeScript applications:** an exporter of observations pauses after a failed delivery and then tries again by itself. When the pause ended between two readings of the clock, no timer was set and the events stayed in the queue until the next request. One reading now decides both questions.
- **Published 0.1.19 has the same fault**, so this is an intended difference, listed in the [upgrade check](upgrade-check-0.1.19.md#only-in-reports-logs-and-exported-events).
- **How it was found:** the red job in the CI run of `91081755`. 300 repetitions on a loaded CPU passed on both versions. With a controlled clock both lost the retry at 4 of 11 positions, now none. That is the symptom of the CI job, whether the job hit this very case is not known.
- **Also covered by the correction:** a failed required checkpoint, an expired background step and a paused exporter under pressure, 33 of 33 positions. The Rust bus already used one reading and has a test now.
- **Checks of the lane:** 543 tests of the Rust consumer with an empty `PATH`, 1,554 native and 173 WASM tests. The old test and its limit of 1,000 ms are unchanged, `added-exporter-wake.spec.ts` is new.

## Time limits of a team start when the work is accepted (2027-01-01)

- **Range:** the commit after `91081755`. Core ABI 1053 → 1054, the matrix stays at 40 done and 78 partial. 11 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams:
  - `workerTimeoutMs` of a task given with `send_input` counts from the moment the task is accepted. A task that runs out of time in the queue fails alone, the task before it goes on.
  - `operationTimeoutMs` of a message that wakes a busy lead or worker counts from the moment the message is accepted, and several messages share one limit. When the lead runs out of time in such an extra answer, `run()` returns the answer before it.
  - The last events of a worker reach a slow `onWorkerEvent` also after `closeWorker`, an interrupt and `dispose`.
- **Rust:** the core owns the clocks (`coordinator/wake_deadlines.rs`), the hosts only run the timers and report the one that fired. `closeWorker` after a follow-up task no longer fails with an error about the order of completion.
- **Checks of the lane:** 542 tests of the Rust consumer with an empty `PATH`, 115 comparisons on 0.1.19, 2,997 WASM tests. Native: 3,015 of 3,017 in the debug build, the two others passed with the optimized build and unchanged limits.
- **CI of `3252f5c9`:** 33 of 33 jobs passed. **CI of `91081755`:** one of 33 jobs failed, one test of 2,446 in "Root tests (native, 1)": `delivery-queue-scheduler.spec.ts`, a paused exporter had not retried after one second. The part did not touch this area. The cause is being examined.

## Slow observers keep every event (2027-01-01)

- **Range:** the commit after `3252f5c9`. Core ABI 1052 → 1053, the matrix stays at 40 done and 78 partial. 12 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - `onEvent` of a run is called for every event. Before, the first call that was slower than `observerTimeoutMs` ended all later calls: 1 of 14 events in a short run, 1 of 5,005 in a run with 500 steps.
  - `onWorkerEvent` of a managed team had the same fault. `wait_agents` and `whenQuiet` wait again until the events of a worker are delivered or timed out.
- **Why no test found it:** a test of our own expected exactly one event. It now expects the 14 events recorded from 0.1.19.
- **Rust:** new `Run::on_event` with one time limit per call. `TeamBuilder::on_worker_event` no longer delays the first model request of a worker.
- **Checks of the lane:** the recordings cover slow, once slow, never ending, throwing and rejecting observers, a full event buffer and `send_input` during the last event. 538 tests of the Rust consumer with an empty `PATH`, 2,598 native and 2,578 WASM tests.

## Closing a worker that does not stop (2027-01-01)

- **Range:** the commit after `48e91c6c`. Core ABI 1051 → 1052, the matrix stays at 40 done and 78 partial. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left: two are closed, and two new ones were found.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams:
  - When `closeWorker` reaches `closeTimeoutMs` because a tool ignores its signal, the place of the worker is free for the next task and `workers()` does not list it. Its name and its write paths stay taken until the tool returns, as in 0.1.19.
  - `snapshot()` lists a worker when it has started, not while it waits in the queue.
- **New, open:** a slow `onEvent` or `onWorkerEvent` of the application loses later events. Found while the order of the members was measured, an old test of our own had recorded the wrong behaviour. It is the next part.
- **Rust:** the queue of the managed team releases the place once and keeps the claims (`managed_queue/settlement.rs`), the same for Rust applications.
- **Checks of the lane:** 533 tests of the Rust consumer with an empty `PATH`, 24 comparisons on 0.1.19, 25 on the corrected native build.
- **CI of `48e91c6c`:** 33 of 33 jobs passed.

## Turn numbers and spill stores without a hint (2027-01-01)

- **Range:** the commit after `64b620ef`. Core ABI stays 1051, the matrix stays at 40 done and 78 partial. 14 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - When a `UserPromptSubmit` hook rewrites a prompt that was stored before the run (`inject` and `runPending`), the next turns have the numbers of 0.1.19.
  - A long output that a spill store has saved counts as saved also when its record has no `retrieval`.
- **Decided:** `cpuMs` of the code mode keeps the CPU time of the worker. The difference is described in the [upgrade check](upgrade-check-0.1.19.md#open-faults) for the project owner.
- **Checks of the lane:** 532 tests of the Rust consumer with an empty `PATH`, 2,200 native tests with all comparison files, 80 comparisons on 0.1.19. WebAssembly runs in CI.

## Arguments of tools inside programs (2027-01-01)

- **Range:** the commit after `46c562f3`. Core ABI 1050 → 1051, the matrix stays at 40 done and 78 partial. 16 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in programs of the code mode:
  - An array with own keys, such as the result of `match`, is accepted as an argument. Getters of an argument are not called.
  - Arguments with more than 64 levels or 16,384 items in one list are refused before the tool runs.
  - The catalog shows the `outputSchema` of a tool also when the SDK cannot check it, marked as unsupported.
- **Rust:** the limits have one owner (`run_engine/program/arguments.rs`), two copies in the binding are gone. They apply to Rust executors too.
- **Checks of the lane:** 38 comparisons on 0.1.19, 1,907 native and 1,852 WASM tests.

## Two tests of the linked memory follow the rules of 0.1.19 (2027-01-01)

- **Range:** the commit after `c458b641`, two test files, no product change.
- One test asked for a memory text of 37 characters, which 0.1.19 refuses too. It uses valid limits now. The other looked for the object of the caller in the packet and compares the three passed fields now.
- The list of tests that the lane runs for a part with memory or a linked port contains both files from now on.

## A hanging model lookup no longer blocks a compaction (2027-01-01)

- **Range:** the commit after `34e74be1`. Core ABI 1049 → 1050, the matrix stays at 40 done and 78 partial. 17 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - `session.compact({ signal })` and `summaryTimeoutMs` end a compaction also while the provider looks a model up or prepares the call and does not react. The session can be used afterwards.
  - A failed lookup for the budget is asked once, not in every step. The model of the summary is looked up only when a summary is written.
  - The listener of `compaction-start` is called before the summary request starts.
- **Rust:** the engine keeps the limit of the summary and refuses a late or mixed answer of the lookup (`compaction/receipt.rs`).
- **Checks of the lane:** 530 tests of the Rust consumer with an empty `PATH`, 3,293 WASM tests, 3,349 of 3,350 native tests in a debug build (a time limit, passed on an optimized build with the same limit), 49 comparisons on 0.1.19.
- **CI of `b12e5d96`:** two tests of our own failed, native and WASM. One asked for a memory text of 37 characters, which 0.1.19 refuses too, the other expected the object of the caller where three fields are passed now. The tests will be corrected, the product stays.

## Old images and own values in the history (2027-01-01)

- **Range:** the commit after `b12e5d96`. Core ABI stays 1049, the matrix stays at 40 done and 78 partial. 19 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - With `imageRetention: { persist: "drop-pruned" }` the limits of the history count what stays after the old images are dropped. Before, the run failed near the limit. A refused input does not delete an old image.
  - An application may give a session a `History` whose rows hold `undefined`, a `Date` or a `Map`. The rows stay as they are in that `History`. Before, the session was refused.
- **Rust:** the trial of the limits is part of the history of the run engine (`history_log/transactions.rs`), the same for Rust applications.
- **Checks of the lane:** 164 WASM tests and 1,441 of 1,442 native tests in a debug build. The last one measures a duration below 100 ms and ran beside a build, it passed three times alone. It did not run the full suites, CI does.

## The memory of an agent is read before every request (2027-01-01)

- **Range:** the commit after `df3e30b2`. Core ABI stays 1049, the matrix stays at 40 done and 78 partial. 21 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - When a tool changes `session.memory`, the next request of the same run has the change. Before, only the next run had it, so a forgotten fact was still sent.
  - `session.memory.remember` reads `id`, `kind` and `content` and ignores other fields, also after the first run.
  - `memory` and `compaction` accept limits up to `Number.MAX_SAFE_INTEGER`.
- **Rust:** new `Session::memory()` with `remember`, `forget`, `items`, `render` and `snapshot`, usable from a tool during a run, and `AgentBuilder::memory_config` with limits and initial notes. The checks of notes and limits have one owner (`memory/config`). Still missing in Rust: a memory of its own outside a session, its restore, and one memory for several sessions.
- **Checks of the lane:** 529 tests of the Rust consumer with an empty `PATH`, 1,844 native and 600 WASM tests, 35 comparisons on 0.1.19. It did not run the full suites, CI does.

## Deep tool arguments go back to Anthropic complete (2027-01-01)

- **Range:** the commit after `d8e80a65`. Core ABI stays 1049, the matrix stays at 40 done and 78 partial. 24 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left. The row about 128 levels keeps its other half: an event of a provider that is nested deeper still fails the request.
- **Corrected for TypeScript applications** (on this branch only, never published): when a history is sent to Anthropic again, arguments of an old tool call nested deeper than 128 levels are sent as they are. Before, `{}` was sent without an error. Arguments that are not valid JSON still become `{}`, as in 0.1.19.
- **Rust:** `anthropic::serialize_body` writes the request directly. `anthropic::serialize`, which builds a tree, returns an error for such arguments instead of losing them.
- **Checks of the lane:** 525 tests of the Rust consumer with an empty `PATH`, 1,676 of 1,677 native tests in a debug build (a time limit of the image test, passed on an optimized build with the same limit), 137 WASM tests, 62 comparisons on 0.1.19.

## A2A sessions and MCP results as in 0.1.19 (2027-01-01)

- **Range:** the commit after `31a0b1be`. Core ABI 1048 → 1049, `mcp` 904 → 905, the matrix stays at 40 done and 78 partial. 24 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - Tasks of one A2A conversation share the call of `createSession`. When the first task is canceled during the call, the next one goes on with its session. `dispose()` waits for an open call within its time limit.
  - A tool of an MCP server may return blocks with `undefined` or other values that JSON does not know. Texts and images arrive as before.
- **Rust:** the rule for a shared session has one owner (`a2a/opening.rs`), used by `AgentServer` and by the TypeScript package. `mcp/server.rs` decides which blocks are written as JSON.
- **Checks of the lane:** 523 tests of the Rust consumer with an empty `PATH`, 1,578 native and 1,767 WASM tests, 21 comparisons on 0.1.19, the concurrent A2A tests 50 times.
- **CI of `31a0b1be`:** 33 of 33 jobs passed. It covers `a0c7027b` and `ffca8ec2` too.

## Tasks on the board go to idle workers only (2027-01-01)

- **Range:** the commit after `ffca8ec2`. Core ABI stays 1048, the matrix stays at 40 done and 78 partial. 26 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams with `collaboration`:
  - A ready task is offered to workers that have completed their work. Before, a failed worker was started again for it.
  - When a worker cannot start for a notice (no free place, or another worker writes to the same paths), the notice stays in its history and the worker reads it in its next run.
- **Rust:** the same rule for Rust applications, both cases are tests of the Rust consumer.
- **Checks of the lane:** 521 tests of the Rust consumer with an empty `PATH`, 1,640 native tests, 85 comparisons on 0.1.19. WebAssembly runs in CI.
- **CI of `5487112f`:** 33 of 33 jobs passed.

## The Codex login test no longer reads during the replacement (2027-01-01)

- **Range:** the commit after `a0c7027b`, one test file, no product change.
- The test waited for a new token by opening the login file again and again. When the file was replaced during such a read, the store refused it, as 0.1.19 does. The test now waits for the change of the bytes and reads the store once afterwards. 200 of 200 runs passed.

## Workers get their own steps and tools (2027-01-01)

- **Range:** the commit after `5487112f`. Core ABI 1047 → 1048, the matrix stays at 40 done and 78 partial. 27 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams:
  - A worker of a deep lead may use two more steps to submit its report, also when `leadSessionOptions` is absent.
  - `leadOnlyTools` with the name of the code tool takes only this tool from the workers. Before, they had no tool of the application.
  - A team can be created when the tools that need an approval belong to the lead only. A guarded tool that workers would inherit is still refused, with the error of 0.1.19.
- **Rust:** the same rules for Rust applications. Which tool a worker may inherit and which guard is missing have one owner (`team/surface_model/capabilities.rs`).
- **Checks of the lane:** 519 tests of the Rust consumer with an empty `PATH`, 2,051 native and 2,029 WASM tests, 110 comparisons on 0.1.19.
- **CI of `494126e4`:** 31 jobs passed, one failed. A test of the Codex login read the file while it was being replaced. 0.1.19 refuses such a read with the same error, so the product stays and the test will be corrected.

## Batches of workers that cannot start (2027-01-01)

- **Range:** the commit after `494126e4`. Core ABI stays 1047, the matrix stays at 40 done and 78 partial. 30 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in managed teams:
  - When the first message of every task of `spawn_agents` is refused, the lead reads which tasks failed and goes on. Before, its run ended with an internal error.
  - A batch whose names and ids cannot fit into the answer (48 KiB) is refused before a worker starts. Before, all workers started.
- **Rust:** both are rules of the team in the run engine, the same for Rust applications. The size check has one owner (`team/surface_model/batch.rs`).

## Exact numbers in MCP and A2A on WebAssembly (2027-01-01)

- **Range:** the commit after `776b7af0`. Core ABI stays 1047, the matrix stays at 40 done and 78 partial. 32 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published): the WASM builds of `mcp`, `a2a` and `sandbox` read numbers with the exact rule that the core build has used already. Before, a value such as `1004.9999999999999` became `1005`. The data part of an A2A message becomes text in the form of `JSON.stringify`, also on the native add-on.
- **Checks of the lane:** 514 tests of the Rust consumer with an empty `PATH`, 1,850 native and 714 WASM tests, the new ones also on the separate WASM files of the packages, 22 comparisons on 0.1.19.

## An edited history no longer locks a session (2027-01-01)

- **Range:** the commit after `8f52ee0b`. Core ABI 1046 → 1047, the matrix stays at 40 done and 78 partial. 33 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - An application may replace a row of the history while a summary is written. The summary counts when its rows are still there. Otherwise only this compaction fails, with the error of 0.1.19, and the session goes on.
  - A tool inside a program that ends the turn does so also when the program fails afterwards.
- **Rust:** the history checks a checkpoint again when it has changed since the start of the summary (`history_log/transactions.rs`). `ToolContext::conclude_turn` is new for Rust applications.
- **Checks of the lane:** 512 tests of the Rust consumer with an empty `PATH`, 1,968 native and 1,912 WASM tests, 25 comparisons on 0.1.19.

## A removed tool of a live registry no longer runs (2027-01-01)

- **Range:** the commit after `87a05ad1`. Core ABI stays 1046, the matrix stays at 40 done and 78 partial. 35 rows of the [open faults](upgrade-check-0.1.19.md#open-faults) are left.
- **Corrected for TypeScript applications** (on this branch only, never published), in `runTurn` and `runAgent` with a live `ToolRegistry`:
  - A call is looked up again when the registry has changed since the last one. A removed tool answers `UNKNOWN_TOOL`, a replaced one runs in its new version. This holds for filtered catalogs and for calls of a program too.
  - A value that a program kept survives when an unrelated tool goes away, and is refused when its own tool was replaced.
  - `load(undefined)` of a program gives the refusal value and no exception.
- **Rust:** the run engine decides when a catalog is read again (`run_engine/model_catalog.rs`), the binding only reports that the registry has changed. `CodeModeBridge::release` is public. A live registry for direct runs of Rust applications is still open in the matrix.
- **Checks of the lane:** 510 tests of the Rust consumer with an empty `PATH`, 1,451 native tests after the last change, 58 comparisons on 0.1.19. WASM runs in CI.

## Approval notices, metadata of failed tools and leaving a stream as in 0.1.19 (2027-01-01)

- **Range:** the commit after `ba3909c2`. Core ABI 1045 → 1046, the matrix stays at 40 done and 78 partial. It closes the first row of the [open faults](upgrade-check-0.1.19.md#open-faults), 36 are left.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - The `approval-pending` notification starts before the permission interceptors, also for a call inside a program, and before the reader sees the permission message. Messages of a program reach the reader at once and no longer wait for the program.
  - A tool that fails or runs into its time limit keeps the `meta` of its definition. An interceptor around it has the last word. `render` runs once for a value that comes after the limit.
  - `return()` on the event iterator waits at most for the teardown time of 30 seconds.
- **Rust:** `ToolMetadata` and one rule for the metadata of a failure (`run_engine/execution/provenance.rs`), used by Rust applications and both bindings. The copy of this decision in TypeScript is gone, and two modules of `js_glue` only call the rule.
- **Two older tests** expected that `render` is not called after the time limit. 0.1.19 calls it once, they say so now.
- **Checks of the lane:** 509 tests of the Rust consumer with an empty `PATH`, 4,750 native and 4,731 WASM tests, 31 comparisons on 0.1.19. Three native tests missed their time limit on the debug build and pass on an optimized one with the same limits.

## Retries of embeddings, released routes and fewer option reads as in 0.1.19 (2027-01-01)

- **Range:** the commit after `eb514a34`. Core ABI 1044 → 1045, the matrix stays at 40 done and 78 partial.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - Embeddings with a retry count of `Infinity` tried again after every error, also after a refused key. Now only the listed codes are repeated, as in 0.1.19.
  - An `expectedSpace` of `null` is refused before a request. The branch had ignored it.
  - An adapter may give up all its routes while the plugin is set up, and claim them again.
  - The Copilot adapter reads each limit once.
- **Rust:** `EmbeddingBuilder::expected_space`, retries without a delay, and a retry limit of 64 bits. The rule which code is repeated has one owner (`embedding/engine/retry.rs`).
- **Checks of the lane:** 506 tests of the Rust consumer with an empty `PATH`, 2,629 native tests in 399 files, 243 WASM tests, 10 comparisons on 0.1.19.
- **Review:** this block and the four before it were read and applied together on 2027-01-01. The GitHub run after the last one covers all five.

## Response log, late options and header selection as in 0.1.19 (2027-01-01)

- **Range:** the commit after `04f710bd`. Core ABI 1043 → 1044, the matrix stays at 40 done and 78 partial.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - `responseLogger` gets all headers of the response again, not seven. Values that can be secret are replaced by `[REDACTED]`, the recording on 0.1.19 is equal for four protocols.
  - The OpenAI and Copilot adapters read their options in the order and at the time of 0.1.19. An option that is set after the plugin was made counts, and a getter is not read in advance.
- **Removed:** the generated copies of all options in both adapters and their generator (90 lines of TypeScript, 80 of Rust).
- **Rust:** `HttpModel::with_response_logger` with `ProviderResponseLogRecord`. Off by default, a panic of the logger does not replace the answer, an interrupted answer is reported once with its partial frames. `provider_http/logs.rs` decides for both languages which headers are read and hidden.
- **Checks of the lane:** 503 tests of the Rust consumer with an empty `PATH`, 1,656 native and 500 WASM tests, 131 comparisons on 0.1.19.

## A new sign-in is saved although the caller left (2027-01-01)

- **Range:** the commit after `5cca95fb`. Core ABI stays 1043, the matrix stays at 40 done and 78 partial.
- **Corrected for TypeScript applications** (on this branch only, never published): when the caller aborted right after the last byte of a sign-in answer, the branch dropped the new grant. The provider had already replaced the old one, so the user had to sign in again. 0.1.19 saves it. The branch does so again for the browser, the device code and the refresh of Codex, and for the device code of Copilot.
- **Unchanged:** an abort before the end of the answer saves nothing, and an abort while an authorization is pending ends the wait.
- **One owner:** `io/bridge/delivery.rs` holds the order between a cancellation and a finished answer. The operation chooses it, the binding only asks.
- **Rust:** a started refresh finishes its check and its write when the caller drops the future. It has a test now.
- **Open:** for a store with revisions, 0.1.19 starts the write with the aborted signal, so its own memory store refuses it. This is the same here.
- **Checks of the lane:** 498 tests of the Rust consumer with an empty `PATH`, 1,353 native tests, 16 comparisons on 0.1.19 (`upgrade-rotated-grant`).

## Stored sessions, history and memory of 0.1.19 open again (2027-01-01)

- **Range:** the commit after `303ad70e`. Core ABI stays 1043, the matrix stays at 40 done and 78 partial.
- **Fixtures:** four sessions saved with the published 0.1.19 (skill, memory, summary, images) are in the repository. Both versions open and run them, and 0.1.19 opens what this branch has saved.
- **Corrected for TypeScript applications** (on this branch only, never published):
  - A session with an activated skill from the file system could be saved but failed at every run after it was opened. The order of the keys in the stored location no longer matters.
  - Own fields of the application in a history row, its event or its `surfaceOp` are kept. The branch had refused such a snapshot. They count towards the byte limits.
  - Tool results without their call and records of a summary that do not fit together are refused when the session is opened, with the texts of 0.1.19.
  - Memory keeps spaces and line breaks at the ends of a text, ignores unknown fields of an item, and checks ids and dates as before.
- **Rust:** `skills::FileReference`, `FileSystemSkills::resolve` and `FileCandidate::reference` find a stored skill again. A reference opens nothing by itself, the file has to be found below the configured directories with the same size and date.
- **Checks of the lane:** 497 tests of the Rust consumer with an empty `PATH`, 1,767 native tests in 347 files, 69 comparisons on 0.1.19.

## Order of parallel tools and background hooks as in 0.1.19 (2027-01-01)

- **Range:** the commit after `ed9001e1`. Core ABI 1042 → 1043, the matrix stays at 40 done and 78 partial.
- **Corrected for TypeScript applications** (both differences on this branch only, never published):
  - A hook with `async`, or with a RegExp matcher that does not match the tool, no longer makes the tools of a group run one after another. Only a hook that can change the call does that.
  - In a group, each call is parsed and classified (`isConcurrencySafe`) after the call before it was started, not all of them in advance.
  - A cancellation while the group starts announces and settles the calls that follow, with `TOOL_ABORTED`, also for a stored result.
- **Rust:** the same rules in `run_engine/schedule/{order,group,cancelled}.rs`, checked through public tool and classifier callbacks (`tool_admission.rs`). A dropped reader does not call application code.
- **Calls over the boundary:** ten parallel tools need 313 JavaScript and 271 Rust calls before and after.
- **Checks of the lane:** 491 tests of the Rust consumer with an empty `PATH`, 1,079 of 1,079 selected WASM tests, the new comparison `upgrade-tool-admission` on 0.1.19.

## Messages during a summary, checkpoints and Stop hooks as in 0.1.19 (2026-12-31)

- **Range:** the commit after `82e3db01`. Core ABI stays 1042, the matrix stays at 40 done and 78 partial.
- **How they were found:** the second comparison of the sources (tools, hooks, sessions), each point recorded on 0.1.19 first. They existed on this branch only.
- **Corrected for TypeScript applications:**
  - `session.inject()` works while a summary is written, automatic or by `compact()`. The message stays in the history and reaches the next request, also when the summary fails or is refused. A message to a team member that writes a summary arrives too.
  - The `checkpoint` hook gets the `logger` of the runtime again.
  - With structured output and tools, a message that arrives during the last work answer goes into the final request directly. The branch had made one request more.
  - When `beforeCompletion` appends to the history itself, the Stop hooks still run. A block without a text sends no empty system message.
  - Several `customInstructions` of PreCompact hooks are joined with one line break, empty ones are left out.
- **Equal after all:** a queued message in a repeated request, together with a continuing `onTurnEnd`, and as an application notice.
- **Rust:** `Session::inject` and `Run::inject` send a message between runs and between events.
- **Checks of the lane:** 488 tests of the Rust consumer with an empty `PATH`, all native comparison specs, both new specs on 0.1.19.

## Ten differences in limits and cost corrected (2026-12-31)

- **Range:** the commit after `9555268e`. Core ABI stays 1042, the matrix stays at 40 done and 78 partial.
- **How they were found:** the decisions of 0.1.19 were read beside the present code. No suite had shown them. All ten existed on this branch only and were never published. Each one was recorded on 0.1.19 first.
- **Corrected for TypeScript applications:**
  - An automatic summary that breaks a limit or fails is charged like any other call. A run whose policy needs usage stops before the paid main request, as in 0.1.19.
  - The policy `estimate` with `maxTotalTokens` goes on when the estimate was accepted.
  - A summary that is refused for its usage no longer replaces the history, and `compaction-end` says failed.
  - `compact()` of a plain session applies no usage policy. `compact()` of a runtime session refuses a summary without usage under a token limit.
  - The own `timeoutMs` of a tool that waits for a person covers the approval too. A tool of this kind inside a program is no longer cut by `maxToolDurationMs`.
  - Reports name an overflow of the token sums, an attempt with only invalid counters counts as missing, and a chunk index may be any safe integer.
- **Shared rule:** `session/compaction/usage.rs` settles every summary (automatic, manual, broken stream) and the deadline of a call has one owner in `tool_deadline.rs`. The Rust SDK uses both.
- **Checks of the lane:** 483 tests of the Rust consumer with an empty `PATH`, 554 native test files (five failures of timed tests on the debug build, all pass on the optimized one with the same limits), 506 comparisons on 0.1.19.

## Tool failures: rendering, fatal errors and overflow in Rust (2026-12-31)

- **Range:** the commit after `59239530`. Core ABI stays 1042.
- **Matrix:** 122 capabilities: **40 done, 78 partial**, 0 missing, 4 only for JavaScript. New: `tool-output`.
- **Corrected in the Rust SDK:** a tool could not end the turn with its error, every failure went to the model. `ToolError::fatal` does that now, and the caller gets the code and the message back.
- **Rust:** `ToolError`, `tool_failure`, `tool_error_disposition`, `TOOL_ERROR_CODES`, `ToolErrorRendering` (standard, legacy or an own function), `render_tool_error`, `Limits::tool_result_overflow`.
- **Shared rules:** which failure is rendered and when the default text replaces the answer of the application (`tool/errors.rs#render_plan`, `#rendering`), and when a large result goes to the store (`ToolOutputOverflowPolicy`). The binding only reads the JavaScript objects and calls the function.
- **`js_glue`:** still 63 modules with business decisions. `agent/tool_errors.rs` already counted as compatibility and has evidence now.
- **Checks of the lane:** 471 tests of the Rust consumer with an empty `PATH`, 1,594 native tests, 21 comparisons on 0.1.19.

## Images, documents and usage counters as Rust functions (2026-12-31)

- **Range:** the commit after `41f7ca0c`. Core ABI stays 1042.
- **Matrix:** 122 capabilities: **39 done, 79 partial**, 0 missing, 4 only for JavaScript. New: `images`, `documents`, `counter-api`.
- **Corrected in the Rust SDK:** an image or a document inside a tool result reached a model that reads only text, and the strict policy did not refuse it. Now the same rule as in 0.1.19 goes into tool results and calls of native tools. The stored history keeps the original.
- **Rust:** `content_has_image`, `project_images_for_text_model`, `text_only_image_text` and the same three for documents, `ModelRequest::project_input`, and the module `usage` with validation, addition, coverage and the bill of a run from its attempts.
- **Shared rules:** what a content block is and how it is replaced (`leaf/message/media.rs`), the class of a provider bill (`accounting/classification.rs`), the summary of a run (`accounting/usage/summary.rs`). They replace two or three copies each.
- **`js_glue`:** still 63 modules with business decisions. This part removed copies from modules that already counted as compatibility.
- **Checks of the lane:** 467 tests of the Rust consumer with an empty `PATH`, 28 comparisons on 0.1.19, native tests.

## Token budget counts every attempt again (2026-12-31)

- **Range:** the commit after `1afc55de`. Core ABI stays 1042. It corrects a regression from `223ad99f` on this branch, never published.
- **Defect:** a repeated model call was counted once against the token limit of a run. Example with a limit of 250, a first attempt with 100 input tokens and a second one with 220 in total: 0.1.19 counts 320 and stops before the tool. This branch counted 107, ran the tool and made one more model call. It affected both languages, and also direct runs, the lead of a team and a provider change after a failure.
- **Correction:** one rule in `accounting/budget.rs`: the larger of the logical call and the sum of its sent attempts. The decision in a run, the report, a merged team bill and the public helpers use it. The second rule in `run_engine/report/projection.rs` is gone.
- **Rust:** an adapter of the application can report its attempts (`ModelRequest::record_provider_attempt`), and `AttemptUsage` says whether an attempt reached the provider.
- **How it was found:** by reading the 0.1.19 source for the next part, not by a test. The comparison (`upgrade-attempt-budget`) has six cases, direct runs and a team.
- **Checks of the lane:** 461 tests of the Rust consumer with an empty `PATH`, 1,665 native tests, 24 comparisons on 0.1.19.

## Steering, a quiet team and results from outside (2026-12-31)

- **Range:** the commit after `9ea87f46`. Core ABI stays 1042.
- **Matrix:** 122 capabilities: **36 done, 82 partial**, 0 missing, 4 only for JavaScript. Done again: `delegate`, now with all its methods and nested types.
- **Rust:** `Team::steer` gives the lead an instruction while it works and releases a parked wait, `Team::when_quiet` waits for all work of the team, `Team::record_outcome` and `AgentTeam::record_outcome` publish a result that came from outside, `member_status` and `member_outcome` read one member. `AgentMemberOutcome` is a type with constructors and getters.
- **Shared rules:** the order of the steps of a steering request (`team/coordination.rs`) and one type for the outcome of a member.
- **TypeScript SDK:** a steering request stops the progress updates before it passes on the text again, as in 0.1.19.
- **Known defect, next part:** the token budget of a run leaves out the attempts of a repeated model call. See [STATUS.md](STATUS.md#known-defects).
- **Checks of the lane:** 458 tests of the Rust consumer with an empty `PATH`, 115 comparisons on 0.1.19, native tests.

## Operations of a team of independent agents (2026-12-31)

- **Range:** the commit after `92f835b1`. Core ABI stays 1042.
- **Matrix:** unchanged at 35 done, 83 partial. The row `team` lost most of its gaps. It stays partial: own ports of the application, held starts and some lifecycle functions are open, by name in the matrix.
- **Rust:** `AgentTeam` now has `send_message`, `followup`, `wake`, `when_idle`, `cancel`, `detach`, `subscribe` and `link_agent`, limits and deadlines (`AgentTeamOptions`), and two event handlers. A session of the team can stream, take options for one run, be read, saved, compacted and reset.
- **Shared rules:** one queue for messages to linked agents serves the managed team, the independent team and the TypeScript SDK (`linked_transport/channel.rs`). One wake state decides for both languages (`TeamWakeState`).
- **Found by the review before the commit, all in the new Rust code:** a member could be detached while its last observer still ran, cancelling a queued wake gave no event, the deadline of an operation started again with each run, a cancelled wake deleted the earlier result. The scenarios were recorded on 0.1.19 first, five tests failed, all pass now.
- **Checks of the lane:** 453 tests of the Rust consumer with an empty `PATH`, 114 comparisons on 0.1.19, 2,066 tests on the native debug build. Two timing tests failed there and pass on the optimized build with the same limits.

## The matrix lists methods and nested input types (2026-12-31)

- **Range:** the commit after `a639f5ff`. No product code changed.
- **Before:** the check listed the exports of each package and the fields of types whose name ends in `Options`, `Input`, `Config` or `Limits`. It listed no method of a public class or interface (479 on 127 types) and no field of other types an application passes in, for example `ToolDefinition` or `ManagedAgentRole`.
- **Now:** each of them is a name of its own, for example `AgentTeam.followup`. A row can only be `done` when every name has a public Rust item or a reason why it cannot exist in Rust.
- **Matrix:** 122 capabilities: **35 done, 83 partial**, 0 missing, 4 only for JavaScript. Six rows went back from done to partial: `usage`, `delegate`, `team-bills`, `code`, `a2a-client`, `a2a-server`. Each names what it lacks. Nothing stopped working, the old count was too high.
- **Checks:** 19 tests of the check, 462 names mapped in the 35 rows.

## Teams of independent agents, transfer of a worker (2026-12-31)

- **Range:** the commit after `45bde245`. Core ABI 1042: an explicit transfer of a worker is a command of its own.
- **Matrix:** 122 capabilities: 41 done, 77 partial, 0 missing, 4 only for JavaScript. The row `team` stays partial: the Rust `AgentTeam` has no limits, no observers and no operations for the application yet.
- **Rust:** `AgentTeam::define` connects agents that each keep their own model, tools and history. They write to each other, wake each other and wait for results. `Team::detach_worker` hands a worker over to the application, `Team::remove_worker` removes an idle one, `TeamBuilder::worker_surface` replaces the team tools of a worker.
- **Shared rules:** composition with roll back (`team/composed.rs`), address and role rules (`team/roster.rs`), failure of an answer (`team/member_support.rs`), the launch rules of a worker (`team/worker_launch.rs`), the end of transferred workers (`team_sessions/disposal.rs`).
- **`js_glue`:** 63 modules still take business decisions, 68 before.
- **Found by the review before the commit, all in the new Rust code:** a message that arrived during the last answer of its recipient was never answered, an answer given by a direct run was missing in `wait_agents`, a queued member was reported as `pending`, a second run on a busy session waited without end, closing had no time limit. Each has a comparison with 0.1.19 now.
- **Hole in the matrix check:** it does not list the methods of public classes (479 on 127 types). The next part adds them, and rows that are `done` today can return to partial.
- **Checks of the lane:** 443 tests of the Rust consumer with an empty `PATH`, 113 comparisons on 0.1.19, 1,953 tests on WASM, native tests on the fast profile.

## Self-check in deep mode, fused actions (2026-12-31)

- **Range:** the commit after `c0122490`. Core ABI stays 1041.
- **Matrix:** 122 capabilities: 41 done, 77 partial, 0 missing, 4 only for JavaScript. New: `deep`.
- **Rust:** an application reads the accepted self-check of an answer, lets a tool that only reports progress run next to it, builds a recovery message without a model, and joins up to 64 tool calls into one action (`ActionFusion`).
- **Shared rules:** the steps of a fused action and its report (`run_engine/program/sdk/fusion.rs`), the check of a self-check (`mode/submission.rs`), the kept answer (`agent_mode/answer/marker.rs`).
- **`js_glue`:** 68 modules still take business decisions, 71 before. The matrix check refuses evidence that is compiled only for the binding.
- **Regression of the TypeScript SDK, fixed:** `defineActionFusion` read the option `steps` once less than 0.1.19 when the list was too long. No release contains it.
- **Found by the review before the commit:** the first version changed error texts and tool names of JavaScript that end in the middle of a character pair, and lost the error code of a program in Rust. Both have tests now.
- **Checks of the lane:** 437 tests of the Rust consumer with an empty `PATH`, 60 comparisons on 0.1.19, native and WASM tests of the changed areas.

## A factory for each worker, closing a team, delegation presets (2026-12-31)

- **Range:** the commit after `5812c845`. Core ABI stays 1041.
- **Matrix:** 122 capabilities: 40 done, 78 partial, 0 missing, 4 only for JavaScript. New: `delegate` and `team-close`.
- **Rust:** a team builds an agent of its own for each worker (`worker_factory`, `worker_session_options_factory`, `worker_session_tools`) within one time limit, and the caller can cancel this setup. `cancel_member` ends the work a message started and leaves the task of the worker running. `Team::close` ends at its time limit, names the members that did not answer, and repeats the first result when it is called again. The three role presets and the delegation text are public.
- **Shared rules:** the order of closing a worker and a team, time limits and their errors (`team/teardown.rs`), the choice of definition, tools and rights of a worker (`team/factory.rs`), the size limits (`team/defaults.rs`), short results (`team/compact_results.rs`). The binding and the Rust host call the same functions.
- **`js_glue`:** 71 modules still take business decisions, 75 before. Seven left with evidence. Two files of the A2A team (`team_work`) had the wrong label and are `business` now, and so is `receiver`, which had left on 2026-12-31 without a shared rule.
- **Found by the review:** a worker that finished while the team waited for a slow member lost its last report in the Rust SDK. Fixed, with a test.
- **Checks of the lane:** 433 tests of the Rust consumer with an empty `PATH`, 109 comparisons on 0.1.19, 3,164 native tests of the changed areas. Two tests with a time limit only pass on an optimized build, as before.

## Selection of program tools, live tool sources, program host (2026-12-31)

- **Range:** the commit after `bee5fce4`. Core ABI stays 1041. No change of the WASM modules or of production TypeScript.
- **Matrix:** 122 capabilities: 38 done, 80 partial, 0 missing, 4 only for JavaScript. New: `code`.
- **Rust:** an agent selects tools or whole sources for its program and hides them from the model. A session can only narrow this selection. A source of tools can be replaced or removed between two turns, and a rejected change keeps the old tools. `ProgramHost` runs one program without a model, and `mcp_tool` offers it as one MCP tool.
- **Shared rules:** the checks of names, limits, visibility and the narrowing of a session are in `tool/grant/access.rs`, the MCP text rules in `code_mode/mcp.rs`. The binding calls them.
- **`js_glue`:** 75 modules still take business decisions, 76 before. The one that left (`nested_grant.rs`) already called the core, so this is a corrected label and not a move. The four other modules of code mode still take decisions while they read JavaScript values, so they keep the label.
- **Found by the comparison:** with two sources, a replaced tool moved behind the second source in the first Rust version. It now keeps its place, as in 0.1.19.
- **Checks of the lane:** 422 tests of the Rust consumer with an empty `PATH`, 111 comparisons on 0.1.19, 1,933 native tests of the changed areas.

## Programs in the turn of an agent, a team with board and stores, benchmark (2026-12-31)

- **Range:** `297d9f53` to `be15ab4c`. Core ABI 1041. One lane works since 08:49.
- **Matrix:** 122 capabilities: 37 done, 81 partial, 0 missing, 4 only for JavaScript. New: `questions`, `team-memory`, `board`.
- **`js_glue`:** 76 modules still take business decisions, 85 before. A module leaves this class only with evidence now: items of the core, comparison specs and what was removed.
- **Regressions of the TypeScript SDK, all fixed:** duration of a tool in `PostToolUse`, `InstructionsLoaded` for skills that the model loads, order of the tools on a team lead with code mode, the conversation id of a worker, an empty `wait_agents` when a worker ends very quickly.
- **Teams:** the application reads and changes the task board, posts in message channels and keeps channels and notes in a store. A store call never holds the lock of the team.
- **Programs:** a program calls the tools of the agent in its turn. A program that ends first cancels its child and waits for it, as in 0.1.19.
- **CI:** a new job builds and runs a Rust application in an image that has only Rust and a C linker. The run of `307cb530` failed in two places, because two specs used options that 0.1.19 does not have and one spec compared two random ids. The run of `be15ab4c` is green.
- **Benchmark of `a479c303`:** see [product-benchmark.md](product-benchmark.md). The start of a runtime in Rust alone went from 2.4 to 0.17 ms. Creating a session became more expensive. Three targets are still not met: start of a runtime, HTTP requests in one of the two plans, peak memory.

## Lifecycle hooks around tools and the A2A server protocol (2026-12-31)

- **Range:** `833dafe6` to `a3269bb6`, three parts of two lanes. Core ABI stays 1038.
- **Matrix:** 122 capabilities: 32 done, 86 partial, 0 missing, 4 only for JavaScript. New: `commands` and `hook-config`.
- **`js_glue`:** 85 modules still take business decisions, no change in this batch.
- **Hooks:** all 21 lifecycle events have typed data in Rust. Hooks around tool calls, command hooks, HTTP hooks and settings files run in both SDKs on the same rules. A panic in a background hook no longer fails the next request.
- **A2A server:** protocol errors, paged task lists, continued tasks, and executors of the application. An executor can publish artifacts in fragments and attach messages to a status. A slow reader gets up to 1,024 updates by default and then an error that names the limit.
- **Kept partial after review:** `http-hooks` (text of a failed custom fetch) and `a2a-server` (updates after a final status, repeated message ids).
- **Two regressions of the TypeScript SDK found:** new comparisons with 0.1.19 for the next part failed on native, and they also fail without that part. The duration of a tool in `PostToolUse` contains the time of the result interceptors (301 ms with an interceptor of 300 ms, 8 ms without one). The hook `InstructionsLoaded` is not called for a skill that the model loads during a run. No release contains them. The next part waits until both are fixed.
- **CI:** the runs of `3627bcbb` and `833dafe6` are green.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## First partial rows: permission handlers, turn hooks, A2A server and clients (2026-12-31)

- **Range:** `2bcd1055` to `3ecef45c`, six parts of two lanes. Core ABI stays 1038.
- **Matrix:** 122 capabilities: 30 done, 88 partial, 0 missing, 4 only for JavaScript. The numbers are the same as before this batch, but the rule is stricter: `4e28cac3` compares every public name and option of the TypeScript SDK with a documented path in Rust. Three rows that were marked as done did not pass (`intercept`, `auto-compact`, `a2a-client`). The last two are closed now, `intercept` follows with the tools.
- **`js_glue`:** 85 modules still take business decisions, 89 before this batch.
- **Interceptors:** a handler can decide about the permission of a tool call and see a denial.
- **Turn hooks:** each hook sees the journal of its turn, can fail with a code, and has a deadline with a bounded time to stop. A checkpoint covers model requests and tool calls. An incomplete run can be formatted by the application.
- **A2A:** the server streams task updates, accepts subscriptions and releases its work on disposal. The client can be supplied by the application, and removing a link twice reports the first outcome.
- **Fixed on the way:** with `onTerminalRecovery` a failed hook ended with `OPERATION_FAILED` instead of its own code, and recovery also ran after an abort. Both differed from 0.1.19 since `223ad99f` and are fixed in `3627bcbb`.
- **Known cost, not measured:** each hook gets a copy of the journal of its turn, also when it does not read it. The rows will be shared with the work on snapshots.
- **CI:** the run of `a5f83576` failed because a test used a sentinel that a generated id can contain. `3d008383` is green, packages too. The run of `3627bcbb` has not finished yet.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## No capability is missing any more: remote members, durable tools, QuickJS (2026-12-31)

- **Range:** `f0be55bc` to `2bcd1055`, five parts of two lanes. Core ABI 1038 (1037 linked members, 1038 QuickJS).
- **Matrix:** 122 capabilities: 30 done, 88 partial, 0 missing, 4 only for JavaScript. The order of the maintainer has its first two steps behind it. The [partial rows are divided into eleven parts](../plans/rust-parity.md#parts-of-p2), and each part has to take the business logic of its modules out of `js_glue` with it.
- **`js_glue`:** 89 modules still take business decisions, 93 before this batch.
- **Teams:** a team can have members on another machine. An A2A link and a transport of the application use the same public interface, and a reply is cancelled exactly once.
- **Tools:** a tool call can be stored, claimed, renewed and replayed after a crash. Both SDKs run the same code for it.
- **QuickJS:** the optional feature `code-mode-quickjs` runs programs of the model in an isolated interpreter. It is off by default and needs a C compiler. It adds 1.6 MB to a stripped application and 23 s to its clean build (one pair on a shared machine).
- **Found in review:** QuickJS does not look at its interrupt inside native string functions. One line with `indexOf` on long strings ignored the time limit for more than 12 s. The executor now answers at the limit plus at most 50 ms, and it refuses new programs while two such threads are still busy. A thread cannot be killed inside a process. An application that needs that has to use a process of its own.
- **Regression against 0.1.19, being fixed:** with `onTerminalRecovery` installed, a failed hook ends with `OPERATION_FAILED` instead of its own code, and recovery also runs after an abort. It came with `223ad99f`.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## Priorities of 2026-12-31: CI, packages, teams, hooks, A2A links (2026-12-31)

- **Range:** `e5453863` to `f0be55bc`, eight parts of two lanes. Core ABI stays 1035. Order of the maintainer: CI and packages, then the missing rows, then the partial ones, and business logic leaves `js_glue` in every part.
- **Matrix:** 122 capabilities: 26 done, 89 partial, 3 missing (linked team members, durable tool execution, an interpreter for code mode), 4 only for JavaScript.
- **`js_glue`:** 93 modules still take business decisions, 101 at the start of this order.
- **Packages:** `scripts/check-rust-packages.sh` packs both crates, unpacks them outside the repository and runs every consumer test against them without Node.js (287 passed on the build machine). It is a CI job now. A published core does not contain `js_glue`.
- **Teams:** roles, mailbox, task board and shared memory, snapshots, timeline and bills, progress and observers.
- **Hooks:** they can run in the background, a matcher may be a regular expression, and a command hook names the signal that ended it.
- **Providers:** registration of plugins, model catalogs with limits, retry policies from the request and the environment.
- **A2A:** the client streams updates, negotiates JSON-RPC, REST and protocol 0.3, sends attachments, follows checked redirects, and stops at the limits and deadlines of 0.1.19.
- **Fixed on the way:** the wake of a lead without a message gave the next worker one model request too many. The TypeScript SDK had this error since `82d3ac3b` (fixed in `1b06b1f3`).
- **CI:** the red run of `fbd95621` had two causes: a hook test needed programs from `PATH`, and one enum was too large for Clippy. `e5453863`, `c02e9474` and `1b06b1f3` are green. In the run of `663c9c72` the new job `packages` failed: a sandbox test waited for a file and never looked at the supervisor. A program that is still open for writing in a forked child cannot start, and the test turned that error into a timeout. The test shows the error now and does not fork at the same time (`a0000947`). Whether this was the cause of that run cannot be proven any more. The run of `a0000947` is green, the packages too.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## Full parity, P4ab to P4e, P8ab to P9d and P3wh — hooks, approvals, observation, sandbox, protocols (2026-12-30)

- **Range:** `f506df78` to `fbd95621`, ten parts of two lanes and one lockfile fix. Core ABI stays 1035.
- **Matrix:** 122 capabilities: 21 done, 90 partial, 7 missing, 4 only for JavaScript. Three rows were closed, 16 were opened. The remaining work is mostly inside the partial rows.
- **Hooks and interceptors:** session start, submitted prompt and stop, with matcher, deadline and failure policy; hooks at the end of a turn; reviews of tool calls and results with `next()`; hooks as commands and HTTP requests, and settings files.
- **Approvals and questions:** fixed, own and interactive brokers with one queue and one limit, a journal before a tool may run, deep and interactive mode, typed questions.
- **Observation:** a bounded queue with content policy, delivery in the background, named exporters with requirement and durability, checkpoints; sinks for the journal, HTTP, memory and OpenTelemetry spans.
- **Execution:** sandbox policy with one-shot and session grants, a supervisor for confined commands with a scrubbed environment, programs through an executor of the application, gates for decisions, conformance checks for providers.
- **Protocols:** wire protocols of the application on the bounded HTTP exchange, typed wire options, an SSE reader, limits per HTTP/2 session.
- **Differences from 0.1.19 found in review, still open:** the budget of a bus shutdown starts too late, a confined command gets no SIGTERM before SIGKILL, a command hook does not name the signal that ended it, hook settings refuse regular expressions.
- **Merge:** both lanes had added `errno` to the lockfiles, which Cargo refuses. Fixed in `fbd95621` before the push. Host, consumer and all their tests compile on the merged sources.
- **CI:** green up to `ba6c2329`. The run of `fbd95621` has started.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## Full parity, P2aef to P1l, P5ab, P7c and P7d — optimizer, limits, skills, A2A (2026-12-30)

- **Range:** `3551a024` to `84c7f218`, seven parts of two lanes and one build fix. Core ABI stays 1035.
- **Matrix:** 122 capabilities: 18 done, 74 partial, 26 missing, 4 only for JavaScript.
- **Requests:** images and PDFs in a prompt, turns without a session, and another model for a single call. A run stops at limits of steps, tokens or time, and the application can estimate usage that a provider does not report.
- **Context:** sections from the application, project instructions and skills from folders. The optimizer archives finished work behind a summary and replaces large tool results with a preview that stays readable.
- **MCP:** replies as event streams, and requests of the server such as `ping` no longer disturb the order. Both were found in review of the first part.
- **A2A:** a Rust application finds a peer by its card, sends messages and serves tasks of several conversations at the same time.
- **Fixed on the way:** the estimator of the TypeScript binding received the signal of the ended request instead of the one of the run (`75afb173`). Skills did not compile without the A2A feature (`dfd0b491`).
- **Open:** a queued A2A task is stored later than in 0.1.19, and cancelling it waits for its turn. Both belong to the part about hosting.
- **CI:** green up to `9c83ca6e`. The run of `dfd0b491` has no failure so far, `84c7f218` has not run yet.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## Full parity, P2aa to P2acd, P3m to P3uv, P7ab — options, structured answers, registry, MCP client (2026-12-30)

- **Range:** `31499daa` to `3551a024`, nine parts of two lanes. Core ABI stays 1035.
- **Matrix:** 122 capabilities: 17 done, 62 partial, 39 missing, 4 only for JavaScript.
- **Requests:** an agent or a run sets reasoning effort, output limit, tool choice, tools of the provider, and extra headers and body fields. An answer can follow a JSON schema, is read as a Rust type and can be checked before it is accepted. Context windows and output ceilings of a model limit the request before it is sent.
- **Models:** a registry whose entries can change while the program runs, and a policy that says when another model takes over.
- **Embeddings:** OpenAI and Gemini over HTTP with cache, token counts and profile.
- **Transport:** HTTP/2 as a feature, and the name of the application in requests.
- **MCP:** a client over HTTP and stdio with limits and bearer renewal, and a handler that serves Rust tools.
- **Fixed on the way:** the signed state of one member of a failover went to the next member (`d3d9736a`). The build without the feature `decision` works again (`3bb6e087`).
- **Found in review, open:** over stdio, a request of the server such as `ping` is taken for the reply, and later calls read the wrong line. Replies over HTTP as an event stream are not read yet. Both are the next MCP part.
- **CI:** green up to `9761f73d`, the run of `3551a024` is not finished.
- **Not measured yet:** the effect on speed and memory of all parity parts since `3b7e32cb`.

## Full parity, P1fg to P1j, P2r and P3h to P3l — journals, four more providers, retry, TypeSafe (2026-12-30)

- **Range:** `3a6a9d84` to `31499daa`, fourteen parts of two lanes. Core ABI stays 1035.
- **Matrix:** 122 capabilities: 12 done, 55 partial, 51 missing, 4 only for JavaScript.
- **Context:** a journal can be compacted, projected and checked without a session, and a session can start from one. The entries that an application writes follow the rules of 0.1.19. A shorter version of a log is accepted only if every line is quoted exactly.
- **Answers:** reasoning and the signed state of an answer are part of the Rust events and go back to the provider after a tool call and after a restore.
- **Providers:** Copilot and Antigravity with sign-in, renewal and requests. A retry policy for any model with the delays of the runtime. TypeSafe answers typed questions with a record of the attempt.
- **Fixed on the way:** a failed write of the Rust journal was reported later or not at all, and half a line stayed in the file (`31499daa`). A test that failed on CI from time to time led to it. TypeScript was not affected.
- **CI:** every job green up to `1dd2f074`. `bb3f48b8` failed only in that test. `b184f21c` and `621ede93` did not compile without the feature `decision`, which also stopped the WASM build of the A2A package: the check of integration records used a function behind that feature. The local gates now compile the smallest feature sets too.
- **Not measured yet:** the effect on speed and memory.

## Full parity, P1b to P1de and P3a to P3g — context, providers and logins (2026-12-30)

- **Range:** `9301d136` to `3a6a9d84`, twelve parts of two lanes. Core ABI stays 1035.
- **Matrix:** 122 capabilities: 11 done, 54 partial, 53 missing, 4 only for JavaScript.
- **Context:** a store for large tool results with the search of ECMAScript, sessions that move large results there and read them back, image retention, limits and a view of the history, and a conversation journal that works without a session. Estimates of tokens are public.
- **Providers:** renewable credentials with one renewal for many callers, OpenAI, Chat Completions, Anthropic and Gemini by name with their official addresses, and Codex with a stored login.
- **Logins:** the files of Codex, Copilot and Antigravity are shared with the TypeScript SDK in both directions. Codex signs in through the browser or a device code and renews its grant, also when another process writes the same file. Copilot signs in through the device flow. Requests with a Copilot login follow.
- **One implementation:** the rules of these parts serve both languages. The TypeScript binding calls them and keeps its behaviour, checked against recordings from 0.1.19.
- **CI:** green up to `bbaf95d2`. The parts after it run in one job for the first time together.
- **Not measured yet:** the effect on speed and memory.

## Full parity, slices P0 and P1 — matrix and compaction (2026-12-30)

- **Range:** `a75bfdf3` to `67a4dab1`. Core ABI stays 1035.
- **Goal:** the maintainer made a complete, independent Rust SDK the primary objective. Plan: [rust-parity.md](../plans/rust-parity.md).
- **P0, matrix:** 121 capabilities with their public items and tests in `rust/parity/features.json`. A check in CI compares them with the declarations of the TypeScript packages and with the tests that ran. State: 6 done, 49 partial, 62 missing, 4 only for JavaScript.
- **P1, compaction:** a Rust session and the members of a Rust team compact by themselves at the threshold and after a refusal of the model, with their own route for summaries. Seven traces from 0.1.19 give the same calls, events and tokens.
- **Found by the comparison:** the bill of a team member in the TypeScript binding counted the tokens of a summary but not its call. Both paths count it now.
- **CI on GitHub** runs for every push of the branch, 23 to 26 minutes. `70ca2418` is green: full suites on native and WASM, 989 upgrade tests on each, 15 Rust checks. On `0d6b140b` one job was red, Clippy on two new test files, fixed in `67a4dab1`.
- **Lanes:** two again since 11:27. One works on context, requests, hooks and teams, the other on providers, protocols, knowledge and operations.
- **Not measured yet:** the effect of these slices on speed and memory.

## Findings 4 and 5 — a team in Rust, performance evidence (2026-12-30)

- **Commits:** `975f6537` (team), `3b7e32cb` (harness).
- **Team:** a lead and two workers with tools run in Rust alone, with a mock model and over HTTP, in seven endings. `Team::total_usage` and `TeamError` are new. The comparison with 0.1.19 found that the TypeScript binding reported 93 of 155 tokens when a team was closed during its work. A worker now stays attached until its bill has arrived.
- **Release check of `3b7e32cb`:** release builds of native and WASM, 17 static checks, the core, host and consumer tests, 976 of 976 `upgrade-*` tests, and the full suites: 9,453 pass, 0 fail, 4 skipped, on each backend.
- **Benchmark:** three valid runs for 0.1.19, native, WASM and Rust alone, see [product-benchmark.md](product-benchmark.md). A timer change for HTTP was tried and left out, because five paired measurements showed no gain (native 1.01, WASM 0.97).
- **Not met:** HTTP requests in a steady process (1.19×, limit 1.1×), start of a runtime (1.5 to 1.6×), peak memory after a few operations (1.02 to 1.37×).

## Correctness findings 1 to 3 — token accounting, Rust CI, streaming (2026-12-30)

- **Range:** `f703fd0e` to `e92c77e2`, six commits and the documents. Core ABI 1034 → 1035.
- **Token accounting:** a cached Anthropic prompt was billed with 5 tokens instead of 23 in the Rust SDK, because its usage had only input and output. It has six optional counters now, for four wire formats. Every HTTP attempt is billed, also one that breaks or times out. In TypeScript four cases of broken attempts were charged to the wrong attempt.
- **Rust CI:** nine test files of the host ran in no job. A script now compares the test files with the tests that ran.
- **Streaming (finding 3, `e92c77e2`):** `HttpModel` waited for the reader inside the loop that handles timers. Delivery is one more pending effect of the core now. Order in one poll: cancellation, deadline of the attempt, idle limit, reader. The bill of a Rust run holds all usage that was decoded, also when its chunk was never read. The callback of an attempt in TypeScript reports only what the reader reached, as in 0.1.19.
- **Full suites (`b957fd6e`):** the 11 failures on the release build of `046cac90` are fixed. One was a difference for users: a tool registry whose `names()` returns a set was accepted.
- **Check:** optimized build of native and WASM, 17 static checks, the core, host and consumer tests, 968 of 968 `upgrade-*` tests on native. The full suites and a release build follow after finding 4.

## Phase 2, lanes S1 to S2 and T1 to T2 — sessions, provider calls and the start of a runtime (2026-12-29)

- **Range:** `daa50f85` to `ea49410f`, one commit per accepted part. Core ABI 1006 → 1025.
- **Method:** two lanes with files of their own. The reviewer reads each part, stacks it on the merged tree, and commits it after build, static checks, the cargo tests of the host and all `upgrade-*` specs on an add-on of the merged tree. The last check has 879 of 879 tests in 127 files. The specs also pass on the published 0.1.19.
- **Sessions:** a TypeScript driver performs what Rust decides, for runs, streams, tool waves, direct turns, hooks, approvals, questions, checkpoints, the task store and summaries. Rust applications get `before_step`, `before_tool`, `approve`, `after_tool_batch`, `MemoryStore` and `Session::compact`.
- **Runtime and providers:** admission, routes, observation batches, start, close and the HTTP call work on typed plans. Credentials stay in the host.
- **Removed:** the old session seal, ledger compaction, turn progress and the second set of team executors (2,173 lines). Their assertions run on the engine now.
- **Calls over the boundary**, WASM, both directions, measured in the lanes:

| Operation | Before S1 and T1 | Now |
|---|---:|---:|
| create a session | 620 | 9 |
| simple request | 2,364 | 132 |
| one tool | 3,613 | 374 |
| direct run | 2,611 | 366 |
| 3 steps × 4 tools | 5,400 | 764 |
| start and close a runtime | 4,363 (before P4) | 2,173 |
| request through a runtime over HTTP | 2,938 (before P1) | 1,640 |

- **CPU against 0.1.19**, native, three alternating pairs on a shared machine with a fast build, so only a direction: simple 0.83×, one tool 0.81×, 3 × 4 tools 0.55×, direct run 1.60×, creating a session 1.62×. The start of a runtime (4.0×), HTTP (1.42×) and observation (1.41×) are from single measurements of T2 before its last parts.
- **`js_glue`** (information): 135,324 → about 127,800 lines. By the main role of each file, about 19,300 hold rules, 65,700 effects of a runtime, 34,400 compatibility of the TypeScript API and 10,000 are obsolete.
- **Not done yet:** the full native and WASM suites on a release build of the merged tree, Clippy for the workspace, each feature alone, and a quiet benchmark. The last full suites are from `e5168068` (9,302 tests on each backend).

## Step 4 closed — final benchmark on int59 (2026-12-25)

- **Build:** int59 `fea0ddfc`. No code change after the gate.
- **Goal:** all conditions are met. Debt 566 (limit 571). agent-3x4 1.37× / 1.35× and team-3 1.40× / 1.39× int32y (native / WASM, limit 1.5×). Every other workload has a median of at most 2.0×. Numbers against TypeScript and int32y: [final-benchmark.md](final-benchmark.md).
- **Smallest margin:** 100 concurrent agents on WASM, 1.91× in 61 alternating runs. The time goes into the optimizer of V8 at the start of the process. A trial on the local branch `int60-dispatch` brings the row to 1.69×. It has no gate yet, so it is not in this build.
- **Soak:** 1 hour, 100,000 turns per backend, no growth of the heap, the RSS or WASM memory.
- **Not part of this step:** push, release, and the 1.25× mark for agent-3x4 and team-3.

## int59 — fewer calls between Rust and JS, a margin for every row (2026-12-25)

```
Base: 1c254ba4 (int58)   Head: int59
Handwritten core TS: 6360 → 6562 (+202)   Files deleted: 0   Files added: 0
Debt (primary): 545 → 566 (+21)
Allowlist added: none   Allowlist removed: none
```

- **Why:** the benchmark of int58 had four rows above 2.0× int32y in at least one measurement: turns-24 on native (2.04×), 1,000 sessions opened at once on WASM (2.05×), 100 concurrent agents on WASM (2.05×) and compaction of 10,000 entries on native (2.01×). While fixing them, a fifth showed up: 128 single appends on native (1.94–2.04×), and schema-16 on native stood at 1.87×.
- **Cause:** each property that Rust reads from a JS object, and each field that it writes, is a call through Node-API or WASM. The Rust code of a turn was as fast as before.
- **Fix:** host functions read or write several fields in one call. Rust still takes every decision. A turn of a session needs 670 calls on WASM instead of 908, and 1,064 on native instead of 1,422.
  - The facts of a run (13 bits) are read once, and the run record is one object literal.
  - Compaction freezes its messages like every other packet instead of walking them from Rust.
  - A single append makes three calls to the host instead of seven.
  - The host runs the parser of a tool before it enters Rust. An error that a parser creates below a Rust frame costs about 3 µs more, because V8 has to walk the native frames.
  - The replay of a caller's history allocates its list of numbers only when the numbers have gaps.
- **Results against int32y (quiet, native / WASM):** turns-24 1.71–1.75× / 1.50–1.58×, 1,000 sessions opened at once 1.65–1.73× / 1.76–1.87×, 100 concurrent agents 1.46–1.66× / 1.88–1.97×, compaction 0.78–0.82× / 1.06–1.11×, single appends 0.77× / 0.93×, schema-16 1.42–1.52× / 1.38–1.50×. No row is above 2.0×. The final numbers are in [final-benchmark.md](final-benchmark.md)
- **Difference between native and WASM, found by the option script:** `tools` given as a `Set` or another iterable works in TypeScript. Native refused it, and WASM ran the session without the tools and without an error. Both now accept it. A value that is no list gives the same `TypeError` on both. `public-options.spec.ts` checks it. int32y already had this difference; the types do not allow such a value.
- **Error codes on native:** an error of a Rust class had `code: "GenericFailure"` on native, because napi adds its status. WASM and TypeScript have no such field. Native now throws a plain `Error`. An empty `traceId` showed it.
- **Differences in options and teams, found late:** two new scripts compare options that are objects of a class (165 cases) and the runs that a team starts itself (22 scenes) with TypeScript. Everything they found existed since int32y, and no gate had shown it, because no test used such options or listened to both observers. Fixed, with specs that also pass on the TypeScript sources (`class-options`, `team-observers`, `team-wakes`):
  - A hook, an observer or a policy that is a method of a class was never called, without an error. `this` of a hook was a frozen copy.
  - A managed team sent the events of its workers to `onWorkerEvent` and again to `team.onAgentEvent`, and the later runs of the lead got the `onEvent`, the model and the output format of the first run.
  - `team.operationTimeoutMs` had no effect on the runs that the team starts, so a model without an answer kept the team busy for ever.
  - `team.cancel` of the lead returned before the run had ended, and cancelling a message run of a worker made the lead start another run.
  - The list of the differences that stay is in [callback-parity.md](callback-parity.md#teams).
- **Core ABI** 985. The calls between the TypeScript host and Rust changed, so an older package must not load the new carrier.
- **Independent reviews (Codex, read only):** 17 to 22.
  - Review 17 found one change of behavior: `definition.id` was read once instead of twice in a turn. It is fixed, and `definition-reads.spec.ts` now fixes the order of all 16 reads.
  - Review 18 found seven points in the last three changes. Four are fixed. One asked for the state that review 17 had already restored. Two stay: a different number of internal `push` calls, and another text when the application replaces `Array.prototype.push` by a number.
  - Review 19 found that an iterator which returns no object never ended. It is fixed.
  - Reviews 20 and 21 read the new team code. They found 13 points, among them a second run when a listener steers the lead, a timer that stayed alive and the missing deadline. Twelve are fixed. One stays: an iterable of tools is read to its end before the tools are checked.
  - Review 22 read the runs that a team starts itself once more, and found four rare cases: a listener that cancels the lead at the start of its run, a next run that started before the observer had the end of the last one, two messages for a busy attached session, and an old last event after an error. All four are fixed, with a test each that also passes on the TypeScript sources.
- **Compared with int58:** 8,418 callback cases on native and WASM, 1,155 cases of memory and workers, 6,105 option pairs on native and WASM, 5,742 option values, 42 recorded read orders of a turn and 3,376 of tool preparation and appends. Only 57 option values differ, all on purpose or closer to TypeScript: 52 values that are no list, for `tools` and `contextSections`, get the `TypeError` of TypeScript; an empty `traceId` has no `GenericFailure` code; and a list or a function as `team` works as in TypeScript. Native and WASM give the same result in all cases
- **Codex tokens:** 473,853 for the six reviews. No lane wrote code.
- **Gate int59:** CI checks 28/28, release steps 20/20 (native, WASM and default suites with 8,334 tests each, 966 cargo tests), packed 28/28, live 63 passed, 1 failed, 3 skipped. The failed test needs the model to write `VERIFIED_HOOK_STOP`, and the model wrote "Verified hook stop". The hook itself ran. As the rules ask, the file ran 3 more times and passed each time
- **Smoke (quiet, median of 3, vs int32y, native / WASM):** agent-3x4 1.37× / 1.35×, team-3 1.40× / 1.39×, agent-8x12 1.31× / 1.33×, program-4 1.34× / 1.34×, history-128 1.44× / 1.56×, stream-2000 1.41× / 1.22×, the others below 1×. Against int58: 0.92–1.03×

## int58 — the checks of the repository's CI, two speed regressions (2026-12-25)

```
Base: 9ebfb3b7 (int57)   Head: int58
Handwritten core TS: 6001 → 6360 (+359)   Files deleted: 0   Files added: 0
Debt (primary): 521 → 545 (+24)
Allowlist added: none   Allowlist removed: none
```

- **Why:** the CI of the repository runs checks that our gate did not run. Several failed since the earlier steps: `pnpm lint` (370 ESLint errors, 34 import cycles), `pnpm workspace:typecheck` (2 type errors), `pnpm test:packages`, the binding contracts and type checks in `rust/tests`, the format check of the type generator, and Clippy for three WASM features on their own. All pass now, and [WORKFLOW.md](WORKFLOW.md) makes them part of the gate.
- **Core TS and debt grew:** no decision moved to TypeScript. The lint rules limit the length of a line, the size of a function and its branches, so long functions became several short ones. The debt stays below 571.
- **Two speed regressions** found by timing before the gate:
  - Since int57 every model step sent the complete history to JS again. The image policy took a mutable borrow of the history in each step, and this borrow resets the record of what JS already holds. agent-8x12 took 1.14× (native) and 1.22× (WASM) of its int56 time. It now borrows only when an image is dropped, and a test in `request_images.rs` checks it. The JSON of a run is back from 339 KB to 98 KB.
  - Splitting `replayHistory` for the lint rules made history-128 about 1.2× slower. Plain loops fix it.
  - The smoke set had no run with a long history. It now contains agent-8x12.
- **Rule changes (reviewed separately):**
  - `eslint.config.mjs`: no `max-params` for `rust-host/**` and three other files, whose signatures follow Rust or the published API; `core-bindings.generated.d.ts` counts as generated.
  - `scripts/package-policy.mts`: the bindings of core are one group in the import graph.
  - `scripts/check-runtime-boundaries.mts`: accepts exactly `.process?.getBuiltinModule?.(`.
  - `scripts/generate-public-types.mjs`: wraps comment lines over 120 columns.
  - `rust/tests/wasm-interface.mts`: names the 22 engine exports that `rust-host` types itself.
- **Independent reviews (Codex, read only):** 15 and 16, 16 findings. Most were a changed read order of a caller's object after a split. 14 are fixed. 2 are kept, because the objects come from the SDK and no caller can replace them.
- **Compared with int57:** 8,418 callback cases on native and WASM, 1,155 cases of memory and workers, 6,105 option pairs on native and WASM, and 5,742 option values. The only difference is the column number in 120 JSON error messages.
- **Codex tokens:** 182,853 for the two reviews. The reviewer wrote the code.
- **Gate int58:** all 28 CI checks 0; all 20 release steps 0; packed 28/28; live gpt-6-luna 63 passed, 1 failed, 3 skipped (document-input). The failed test only needs the model to write a marker; its file passed 3 of 3 repeats.
- **Smoke (quiet, median of 3, vs int32y, native / WASM):** agent-3x4 1.38× / 1.43×, team-3 1.44× / 1.42×; every other workload ≤1.53×. Table in [STATUS.md](STATUS.md).

## int57 — logic out of generated TypeScript, callback and option parity (2026-12-25)

```
Base: f15bfe9e (int55)   Head: int57
Handwritten core TS: 5921 → 6001 (+80)   Files deleted: 1 (run-descriptor.ts)   Files added: 0
Debt (primary): 537 → 521 (-16)
Allowlist added: none   Allowlist removed: none
```

- **Why:** the step 4 block below says "the goal is met". That was too early. Generated TypeScript files still held SDK decisions, which the plan forbids, and five rows had no margin against the 2.0× limit. This commit contains int56 and int57, because int56 did not pass its gate.
- **Generated TypeScript:** the decisions in the generated files moved to Rust, among them `run-receipts.ts`, `graph-flags.ts` and `item-scan.ts`. A new gate step, `scripts/check-generated-logic.mjs`, fails when the logic of a generated file changes without a review. 172 of 1,078 generated files have a reviewed entry; the others contain no branch, comparison or default.
- **Speed:** the calls between Rust and JS fall from 10,966 to 9,277 (native) and from 6,172 to 5,877 (WASM) for agent-3x4, and from 12,247 to 10,502 and from 7,011 to 6,769 for team-3.
- **Callbacks:** a generator runs 8,418 cases of user callbacks in a session and 1,155 for memory and team workers against the published TypeScript. 12 cases have another outcome. The maintainer accepted them. Native and WASM agree in every case. Method, counts and the list: [callback-parity.md](callback-parity.md).
- **The first gate of int56 failed** with four real regressions in the output limit, the caps of the ledger and the record of an aborted model call. No callback case had shown them. int57 fixes them, and 5,742 option values, 6,105 option pairs and scripts for each way a model call can end now cover these areas.
- **Independent reviews (Codex, read only):** 9 to 14. All findings are fixed or listed in callback-parity.md.
- **Core ABI** 984.
- **Codex tokens:** reviews 9 to 14 used about 625,000. The reviewer wrote the code.
- **Found late:** `pnpm lint`, `pnpm test:packages` and three checks of the bindings fail on this branch since the earlier steps. The repository's CI runs them, our gate did not. int58 fixes them and adds them to the gate.
- **Gate int57:** all 20 release steps 0; packed 28/28; live gpt-6-luna 64 passed, 3 skipped (document-input needs a PDF fixture). No smoke: int58 gets it.

## Step 4 closed — final benchmark and clean-up (2026-12-24)

- **Build:** int55 `f15bfe9e`. No code change after the gate.
- **Result:** this block first said that the goal is met. It was not, see int57 above. Debt 537. agent-3x4 1.39× / 1.44× and team-3 1.43× / 1.39× int32y (native / WASM). Numbers against TS and int32y: [final-benchmark.md](final-benchmark.md).
- **No margin:** five rows are at 1.9–2.0× int32y. They are listed with their spread under "What is left".
- **Soak:** 1 hour, 100,000 turns per backend, no growth of the heap or of WASM memory.
- **Repeated on a quiet machine:** the first repeats of the borderline rows ran next to the soak and are not used.

## int55 — step 4, workloads above the limit (2026-12-23)

```
Base: c43fc33a (int54)   Head: 5be13d9a
Handwritten core TS: 5733 → 5921 (+188)   Files deleted: 0   Files added: 0
Debt (primary): 537 → 537 (0)
Allowlist added: none   Allowlist removed: none
```

- **Why:** the full step 4 benchmark on int54 found three groups above 2.0× int32y that the smoke set does not contain: bounded JSON (up to 5.7×), schema-16 on native (2.1×) and the MCP catalog with 160 tools (2.3×).
- **Cause:** one Node-API or WASM call for each property of a caller's object. The objects are JSON values, tool schemas and tool arguments.
- **Fix:** `primitives/json-check.ts` and `agent/tool/schema-snapshot.ts` now read all own descriptors in one JS pass and give the facts to Rust. Rust sets the limits, names the facts that end the pass, decides and builds every error. Tool preparation makes fewer calls, and WASM passes records of up to 16 fields without an array.
- **Core TS grew by 188 lines**, almost all in those two files. Both were already on the allowlist. The reviewer read them again for D2 and updated the reason of each file; the allowlist itself did not change.
- **Compatibility checks:** 200,000 random JSON graphs (proxies, getters, cycles, foreign prototypes, deep paths) and 20,000 random tool definitions gave the same results and the same read order as int32y. Two new specs describe the read order; they also pass on int32y.
- **Independent review (Codex, read only):** 15 possible behavior differences against int54 and a list of branches for D2.
  - Fixed: the two passes keep their state in own linked entries and use built-ins captured at load, so an application that replaces `Array.from` or `Number.isFinite` can't change a verdict; the live lookup of `Reflect.get` between two callbacks; the error for a catalog whose `get` isn't a function, with its original test; the conditions that end a pass now come from Rust.
  - Kept, because they equal the published TypeScript: numeric conversion of schema limits, the check order for a revoked function proxy in a schema, and no intermediate object or discarded error while a tool is defined.
  - Fixed after a second read: the limits of a schema are call arguments, not elements of an array; a scalar descriptor reads its value before the membership check, as before.
  - Kept: the ancestor list of a generic JSON snapshot is Rust data, so a replaced `Set.prototype.delete` no longer runs for it.
- **Core ABI** 983, because Rust calls new host functions.
- **Smoke (quiet, median of 3, vs int32y, native / WASM):** agent-3x4 1.39× / 1.44×, team-3 1.43× / 1.39×; every other workload ≤1.42×. With warm-up: agent-3x4 1.36× / 1.70×, team-3 1.44× / 1.50×. Against int54 everything is within 0.95–1.06×.
- **Gate int55:** all 19 release steps 0; packed 28/28; live gpt-6-luna 64 passed, 3 skipped (document-input).
- **Codex tokens:** two read-only reviews, 151,510 together. The reviewer wrote the code.

## int54 — steps 2 and 3 of the plan (2026-12-23)

```
Base: dad667fd (int53)   Head: be1781f0
Handwritten core TS: 6451 → 5733 (-718)   Files deleted: 10   Files added: 0
Debt (primary): 1984 → 537 (-1447)
Allowlist added: 32 files (reviewed separately)   Allowlist removed: none
```

- **Where the debt went:** 718 lines left TypeScript. The other 729 are the net effect of the allowlist review: 32 files that, after the conversion, only define public classes, supply JS callbacks, read caller objects once or forward to one Rust call. The reason for each file is in `scripts/measure-core-debt.mjs`.
- **Step 3 (Rust decides):** answer markers, repeat keys, output schema, public messages, tool admission errors, replay and entropy, session compaction, linked histories, session option facts, call configuration, skill lookup, hook deadlines, program questions and grants, single tool dispatch, turn port, spill reader and shared memory.
- **Step 2 (speed):** Node-API string references for property names (the addon now declares Node-API 10 and falls back on older hosts), one table for static names, grouped reads and writes, replay rows as bytes, one-call object spread, small byte results copied instead of lent, shared team catalogs, mimalloc in the native addon, fat LTO.
- **Dependency:** serde moves from 1.0.229 to 1.0.230. crates.io withdrew 1.0.229 on or before 2026-12-23, so `cargo deny` failed in the first run of this gate. The exact pin would also have stopped new Cargo users from resolving the SDK. The source difference only removes support code for old compilers.
- **Costs:** a release build takes longer (fat LTO), and the native addon has one new dependency (mimalloc).
- **Crossings:** the raw count for agent-3x4 rose (native 9,340 → about 10,400), because a named read is now two cheap calls instead of one expensive call. Time fell by a quarter. Time is the deciding criterion, so rule 3 is recorded as not met on the count.
- **Reviews:** two change-focused reviews. Not changed, with the reason:
  - Rust signatures changed: no crate has been released yet.
  - New surface nodes for each call, no `length` read, and own properties in the tool context: same as the original TypeScript.
  - `length` of Symbol-keyed prepare callbacks: internal protocol between SDK packages.
- **Generated files with logic** (not counted as debt): run-receipts.ts, embedding/item-scan.ts, primitives/graph-flags.ts. Step 4 reports them.
- **Smoke (quiet, median of 3, vs int32y, native / WASM):** agent-3x4 1.40× / 1.41×, team-3 1.42× / 1.40×; every other workload ≤1.44×. With warm-up (7 rounds): agent-3x4 1.37× / 1.46×, team-3 1.38× / 1.49×. Against int53, agent-3x4 takes 0.73× / 0.88× and team-3 0.78× / 0.85×; history-128 is slower (1.64× / 1.87×). Table in [STATUS.md](STATUS.md).
- **Gate int54:** all 19 release steps 0 (fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, api, wire-bindings, companion-bindings, suite-native, suite-wasm, suite-default, test-edge, test-node, cargo-tests, deny); packed 28/28; live gpt-6-luna 64 passed, 3 skipped (document-input).
- **Codex tokens so far:** arch 52.3M, wire 23.3M, runtime 14.5M, plus two review runs. The reviewer wrote the code of this integration.

## int53 — int33h and the history/stream fix (2026-12-23)

```
Base: 632be638 (int50)   Head: a63e6747
Handwritten core TS: 8202 → 6451 (-1751)   Files deleted: 4   Files added: 1
Debt (primary): 2677 → 1984 (-693)
Allowlist added: none   Allowlist removed: none
Deleted: single-selection.ts, run-session-lease.ts, run-tool-batch.ts, tool-definition-checks.ts
```

- **Contents:** int33f and int33g (below), wire-7/7b, arch-8, opt-1c, runtime-10a (abandoned session drives are collectible), 20 s timeouts for four tests that only fail under load; core ABI 981.
- **Regression found and fixed:** the first gate run failed `suite-default` twice on real slowdowns from wire-7 and arch-8 (long histories and long model streams). `a63e6747` visits rows, blocks and deltas in one crossing. No timeout was raised for it.
- **Smoke (quiet, median of 3):** agent-3x4 1.75× native and 1.66× WASM, team-3 1.92× and 1.65× against int32y. Everything is ≤2.0× int32y and ≤1.15× int50. The smoke now includes append-128, batch-2048 and stream-2000.
- **Gate int53:** all 19 release steps 0 (fmt, clippy, wasm-clippy, artifacts, workspace, cli, tsc, boundaries, generated, api, wire-bindings, companion-bindings, suite-native, suite-wasm, suite-default, test-edge, test-node, cargo-tests, deny); packed 28/28; live gpt-6-luna 64 passed, 3 skipped (document-input).
- **Codex tokens so far:** arch 52.3M, wire 23.3M, runtime 14.5M (all lanes stopped).

## int33g (2026-12-22)

```
Base: fc46e37e (int33f)
Handwritten core TS: 7326 → 6815 (-511)   Files deleted: 2   Files added: 0
Debt (secondary): 2319 → 2136 (-183)
Deleted: single-selection.ts, run-session-lease.ts
```

- **Chunks:** arch-7/7b (ec91b80d), runtime-8 (a1aa6fde), runtime-8b (private WASM start hook), wire-6d (757a19c6, large WASM arrays); core ABI 975.
- **Why 8b and 6d:** gate int51 on int33f failed companion-bindings and suite-wasm; see [STATUS.md](STATUS.md).
- **New rule:** a chunk that touches rust/wasm or rust/native runs wire-bindings and companion-bindings before delivery.
- **Gate:** int52. Details: [runtime-8](slices/runtime-8.md).

## int33f (2026-12-22)

```
Base: 632be638 (int50)
Handwritten core TS: 8202 → 7326 (-876)   Files deleted: 1   Files added: 0
Debt (secondary): 2677 → 2319 (-358)
Deleted: tool-definition-checks.ts
```

- **Chunks:** arch-6/6b (fd727f43), wire-5/6/6b/6c (fb5bbc02), runtime-7 (21b4130a); core ABI 970.
- **Bindings:** `define` for literal fields and `set` only for real assignments; WASM intrinsics captured at init; `global_value` returns the real constructor; WASM `instanceof` errors match native.
- **Diagnostics:** non-callable messages are built in Rust from the source label, because engine messages change when the shipped bundle is minified.
- **Gate:** int51 failed on two defects, fixed in int33g; never committed on its own. Details: [arch-6](slices/m5b-arch-6.md), [arch-6b](slices/m5b-arch-6b.md), [wire-6b](slices/wire-6b.md), [runtime-7](slices/runtime-7.md).

## int33d and int33e — int50 632be638 (2026-12-22)

- **int33d:** perf recovery attempt 2, arch-4c/4d, wire/runtime/arch cold1; core TS 8,929; gate int49 green.
- **int33e:** arch-5 (a9e6927e) and runtime-6 (1f1677cc); core TS 8,202, debt 2,677, ABI 965; gate int50 green.
- **Smoke:** 1.17–1.79× int32y, 0.81–1.15× int33d; live gpt-6-luna 64/64.

## int33a — bec4a958 (2026-12-21)

```
Base: ed097374 (int32z)   Head: bec4a958
Handwritten core TS: 10269 → 8744 (-1525)   Files deleted: 4   Files added: 1
Debt (secondary): 4785 → 2691 (-2094)
Deleted: program-authority.ts, run-effect-logger.ts, tool-arguments.ts, tool-expiry.ts
```

- **Chunks:** arch-2/3 (3b73a006), wire-3 (49fd8b30), runtime-3b/4 (0e8d44b3); core ABI 948.
- **Allowlist audit:** 16 of 18 additions accepted. `run-turn-input.ts` and `run-turn-port.ts` were rejected and are charged again, so debt is 2,780.
- **Gate:** not run yet. int47 (int32z) failed on the missing CLI tsdown entry and two Rust files over 400 lines; both are fixed in int33a. Open blocker: the runtime-4 specialty-redirect regression, to be fixed in runtime-4b.
