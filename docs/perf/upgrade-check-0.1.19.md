# Upgrade check against 0.1.19

Before a release, the whole SDK was compared with the published 0.1.19: is an application that upgrades still served in the same way? This document has the areas that were checked, the faults that were found and fixed, and every difference that is left. A difference that is listed here is **not accepted yet**. That is the decision of the project owner.

The first comparison ran from 2026-12-26 to 2026-12-28 on the builds of that time. On 2026-12-31 it was repeated on a release build of commit `626ca4f4`: 88 comparison scripts, the complete tests of 0.1.19 on the native add-on and on WebAssembly, exports and types, Bun, Deno, Jest, Vitest, Next.js, esbuild and worker threads. It found no difference besides five faults in the lifecycle hooks, which are fixed since then, and the rows of this document. It missed two faults of managed teams, because no script gave a worker its own conversation id or let a worker end before the lead waited for it. Both have tests now. On 2027-01-02 everything ran again on a release build of `7dcb6b26`, together with random requests and replies for all providers, MCP, the sandbox, skills, hooks and decisions. Two differences were new, they are the [open faults](#open-faults) below. These areas have to run again on the build that is released.

## Open faults

**Three confirmed differences are open, and the upgrade is not released as safe yet.** Since 2026-12-31 the source of 0.1.19 was read beside the present code, area by area, because the scripts below had missed faults. Every difference of that reading and of a second pass over its notes is corrected on this branch. Nine more came up on 2027-01-02 while the migration moved the same code, they are corrected too. The repetition of all comparisons on a release build of `7dcb6b26` on the evening of that day found the two in this table. None of it was ever published. All comparisons have to run once more on the build that is released, see the [state of the whole check](#state-of-the-whole-check). A new confirmed difference goes into this table and has to be fixed before a release.

| Area | 0.1.19 | This branch |
|---|---|---|
| Order of events and callbacks | a session of a runtime agent with `onEvent`, `beforeStep` and `lifecycleHooks`: `step-end` can come before or behind the `beforeStep` of the next step, this depends on the timing | `step-end` comes first in the first step, but behind `beforeStep` from the second step on, also in runs where 0.1.19 delivers it first. Every other kind of run has `step-end` first in every step. New since `626ca4f4` |
| Errors of `session.compact()` | a summary that is not shorter than its source gives an `Error` | a `TypeError` with the same message. New since `626ca4f4` |
| Numbers beyond the range of a double in the arguments of an earlier tool call (`1e999`), Anthropic and Gemini | the next request sends `null` | the native add-on sends `null` as well, WebAssembly sends the number as the model wrote it. The builds of December were wrong there too, in another way |

The CPU limit of code mode (`cpuMs`) was run on 2027-01-01 and is different on purpose: it counts the CPU time of the worker, 0.1.19 counted the time of the wall clock. On a busy machine a program gets more time than before, on a quiet one the same, and `wallMs` still limits the whole program. Node versions without `process.threadCpuUsage` count the wall time as before. The project owner decides whether this stays. The other suspicions from the reading were run and behave as in 0.1.19, which rules out only the cases that were run.

### State of the whole check

| Part | State |
|---|---|
| Exports and types, packages outside core, unchanged tests of 0.1.19, stored data in both directions, Jest, Vitest, Bun, Deno, worker threads, esbuild, Next.js, errors and defaults | compared, last on 2027-01-02 on a release build of `7dcb6b26`. This found the two rows above |
| All comparison scripts and random comparisons on WebAssembly | run on 2027-01-02 on the same build. 87 of 89 scripts give the numbers of the native add-on. One more case differs in the other two: the first run of a process takes longer with WebAssembly (77 ms instead of 35 ms), and, in two of eight runs, a hook that leaves while the first step starts. The random comparisons found the third row above |
| The new core with the published companions of 0.1.19, Node 22.18 | compared on 2027-01-02 on the same build, equal. The companions of 0.1.19 show fewer differences on the new core than the new ones |
| Install without scripts or optional packages, Node 22.12, unsupported platforms, `vm`, read-only paths | compared, last on the builds of December 2026. The CI checks the installed packages in every run |
| Reading the source of 0.1.19 beside the present code, and running what it found | done for all areas |
| Fixes | three open, see the table above |
| All comparisons again on the build that is released, final gate | open, after the migration, because every part still changes code |
| Size and start, hosts without WebAssembly | measured, a decision of the project owner, see [Size and start](#size-and-start) |
| Upgrade guide and CHANGELOG | a draft exists, [upgrading-to-rust-core.md](../upgrading-to-rust-core.md). The final numbers and the decisions of the project owner are missing |

## Credential stores with versions

For Antigravity and for Codex stores with versions, both 0.1.19 and the new version pass the aborted signal to `commit` when the caller cancels during a refresh.
A store that checks the signal keeps the previous grant. Using a separate signal for the write would change that
behaviour and needs the maintainer's approval.

## Requests after a cancellation

In 0.1.19 and in the new version, `withRetry` and `withFailover` call the adapter once although the signal was aborted before the call. Both can also send a request after an abort inside `prepareCall`, `shouldFailover` or `onFailover`, and a stream can be tried again when the abort comes in the moment in which the wait ends. Nothing was changed there. "No request after a cancellation" would save requests, but adapters of an application would see other calls. That needs the maintainer's approval.

## How it was checked

The 31 packages of 0.1.19 were installed from npm, the new build next to them. Scripts run the same story on both and compare the outcome, the error, the events, the history, the requests to the model, the order of the callbacks, the run report and the exported events. The new build uses the native add-on; WebAssembly runs the same core and has its own test runs in the gate.

| Area | What was compared | Result |
|---|---|---|
| Exports and types of all packages | names under every condition (node, browser, bun, deno, workerd, edge-light), declarations, a consumer project written for 0.1.19 and compiled with TypeScript 6.0.3 | the same names; the 0.1.19 code compiles. Types that applications extend, such as `FinishReasonMap` and `ContentBlockMap`, are still open for extension |
| Install and first use | npm, pnpm, Bun, install without scripts, without optional packages, unsupported platform, Node 22.12, 22.18 and 24.13, `vm`, worker threads, read-only and Unicode paths, webpack, Vite 8, Rollup, Next 16, `import` and `require` | works after fixes. See [Size and start](#size-and-start) |
| Mixed versions | new core with every 0.1.19 companion, new companions with the old core | new core with old companions works for all packages. New companions need the new core |
| Data written by 0.1.19 | session snapshots, history, memory stores, journals, auth files | read with the same result |
| Packages outside core | providers, protocols, provider-http, auth, MCP, a2a, sandbox, hooks-node, skills, instructions, observability, code mode, embeddings, decisions | the same after fixes, except for the rows below |
| Agent runs through sessions | options, tools, interceptors, hooks, approvals, questions, budgets, retries, forced answers, compaction, memory, skills, streams, aborts and new input at every event, failed requests, 3,600 random stories. Also every callback that throws (2,520 cases) or returns (5,568 cases) an unusual value, every method of the session called inside every callback (590 cases), consumers and callbacks that wait for each other (2,073 cases), and the async context (`AsyncLocalStorage`) in every callback | the same after fixes, except for the rows below |
| Direct API | `runTurn` and `runAgent` with every option, `finalize`, control tools | the same after fixes, except for the rows below |
| Managed teams | 3,400 random stories with a virtual clock: runs, messages, waits, closes, factories, hooks, slow tools and limits. Also every control tool with wrong arguments, every way in which a worker can end (48 cases), hooks that refuse a start, removed workers, and members that the application adds itself | the same after fixes, except for the rows in [callback-parity.md](callback-parity.md#teams) |
| Teams of the runtime API and `createDefinedAgentTeam` | 938 cases: member options, sessions, memory, observers, limits, messages, waits, errors, options as class objects. 91 cases with remote agents | the same |
| Objects of the application | stores, skill providers, tool sources, exporters, brokers, adapters, caches and hooks written as classes, frozen, with getters, or used again for the next call | the same after fixes, except for the rows below |
| Subclasses of exported classes | `History`, `AgentMemory`, `AgentTeam`, `ToolRegistry`, `ModelRegistry` with every method overridden | overridden methods are called with the same arguments and their results count. 28 of 104 cases differ, all in the number or the order of reads, see [Subclasses and spies](#subclasses-and-spies) |
| Building blocks | approval and question brokers, spill stores, retry, failover, action fusion, context optimizer, evidence reducer, schema tools | the same |
| Exported functions and classes | 402 functions with 74,316 calls, random call sequences on `History`, `AgentMemory`, `BlockAssembler`, `ToolRegistry` and `TextAccumulator` | the same for arguments of the documented types, after fixes |
| End of the process | 21 programs that leave something open: a run, a stream, an approval, a runtime, a team, an error in a timer | the same exit code, output and time |
| The tests of 0.1.19 | the test tree of the tag, unchanged, on the new build | 5,234 tests in 392 files: 5,187 pass, 44 fail, 3 are skipped. The 44 and two files that cannot be loaded read private fields, private modules, the source tree or the release script. None of them shows another behaviour. On 2026-12-31 on the native add-on 5,184 pass and 47 fail, on WebAssembly 5,185 and 46. On 2027-01-02 5,185 pass and 46 fail on both, the same ones. Two more tests than before compare a hash of the declarations of `core/provider` and `provider-openai`, where only comments and the order of imports changed. The last one creates and closes 1,030 teams within 5 s, which the native add-on missed once on a busy machine (5.8 s), see [Objects without work](#objects-without-work) |

Every fix has a test that also passes on the TypeScript of 0.1.19. They are the `upgrade-*.spec.ts` files in `tests/unit/rust-host`, together with the `team-*` files.

## Faults that were found and fixed

These faults were in the Rust versions int32y to int59. None of them was ever published.

**Runs that hung, crashed or were refused**

- A run never ended when an approval called `next()` after the time limit of its tool, or after an abort.
- The native add-on crashed in worker threads and on Node 22.12. WebAssembly takes over there now.
- Seven packages could not be loaded by Node together with a bundler condition such as `edge-light`.
- Runs with a trace id, conversation id or run id of the application that is not a UUID were refused.
- Direct runs refused options that 0.1.19 ignores, fractional time limits, and routes without a model or provider. Empty values such as `tools: null`, `finalizeSteps: null`, `onMissing: null` or `beforeCompletion: false` ended the run.
- `session.close()` aborted an active run. In 0.1.19 it refuses and the run goes on.
- A team message that was open when the runtime closed was an unhandled rejection, which ends a Node process.
- A deep run crashed when a `Notification` hook ran near the step limit.
- A resumed session lost its memory binding.
- A managed team blocked the whole process when a worker was refused at its start, for example because of a `usagePolicy` without an estimator: the worker stayed `running` and `whenQuiet()` never gave the control back.

**Tool calls**

- After an abort, a fatal error of a sibling or a time limit: `after` interceptors were not called, code behind `next()` in `around` never ran, and calls were left without a result.
- Parallel tools behind an `around` interceptor started only when all siblings were approved, and a fast result waited for the slowest tool.
- Lifecycle hooks and checkpoints were skipped for `submit_result` and `request_user_input`.
- Programs: a question of a nested call had no event, nested calls had no `durationMs`, a call that was still open when the program ended was dropped, and a hook stop left no result.
- Programs that end while a nested call is open: `after` interceptors and `PostToolUseFailure` hooks did not hear the end, the broker of the call never saw an abort signal, and the run did not wait for a call that goes on.
- An abort or `close()` while a question or an approval is open ended the run with an internal error, or did not wait for the broker.
- A deep run asked the model for a self-check after the person had left the question.
- Custom error texts of tools were ignored in some paths, and invalid tool calls were accepted.
- A tool inside a program that ended the turn was forgotten when the program failed afterwards, so the run sent one more request.
- In a direct run with a live `ToolRegistry`, a tool that an earlier call of the same step had removed still ran, and a replaced one ran in its old version, also inside programs. `load(undefined)` of a program threw an exception.

**Lifecycle hooks**

- `StopFailure` did not fire when a callback or a full history ended the run. `SessionEnd` of a failed run fired only at `close()` and with the reason `close`.
- `continue: false` did not reach the caller of `runAgent`.
- A slow `Notification` hook delayed a question, and the event of the question came before the broker knew it.
- Direct runs that were refused at their start called no hooks. `SessionStart`, `UserPromptSubmit`, `StopFailure` and `SessionEnd` hear of them again.
- The files of a skill provider were read before `SessionStart`, and prompts that the hooks had already seen were given to them again.
- Hooks still ran behind an abort: `PostToolBatch`, and `SessionEnd` for a run that its caller had stopped. A slow `SessionEnd` hook held back the last events of the run.
- A question that failed did not reach the `PostToolUseFailure` hooks, and a `Notification` hook could not stop it.
- `UserPromptSubmit` hooks heard of a message that came beside the tools before the `beforeStep` callback saw it.
- `durationMs` of `PostToolUse` contained the time of the `after` interceptors.
- The `approval-pending` notification came behind the permission interceptors, a failed tool lost the `meta` of its definition, and `return()` on the event iterator could wait longer than 30 seconds.
- `InstructionsLoaded` did not fire for a skill that the model loads during a run or that a resumed session brings along, so a hook could not stop the run there.
- The hooks of a managed lead saw the raw arguments of `wait_agents`, `get_agent_result`, `send_input` and `spawn_agents` instead of the checked ones, and `PreToolUse`, `PostToolUseFailure` and approvals ran for a call with invalid arguments.
- The tool hooks of a team worker had no `agentId` and `agentType`.
- The program tool on the lead of a managed team was refused as unknown.

**Input and stops in the middle of a run**

- An application that stopped at the `span-start` event of a request still paid for that request.
- A stop at `step-start` did not send the request, and a stop at `tool-call` did not start the tool. Both start and are cut off, as in 0.1.19.
- A message that came during a slow `beforeStep` could reach the model one request too early. A message that waited while tools were cut off was stored behind the note of the interruption.
- Calls that a limit refuses were announced in another order when a hook or an interceptor can change arguments, and the refusal waited for the slowest sibling.
- A run whose request failed ended with another outcome when the application stopped at the end of that step.
- A stop at `tool-call` did not start a tool that has an interceptor, so its `after` was never called. A stop at `turn-start` lost the last events of the run, or the text that a `UserPromptSubmit` hook had added. A stop inside `broker.request` hid the approval.
- A stop at the first `tool-call` of a reply with two parallel calls could still start the second tool, and a stop right after the span of a tool call opened skipped its `before` interceptor.
- A stop at the `usage` event lost the finished model call and its tokens in the report. A stop at `turn-start`, between two steps, or between a reply and its tools left other events, results and hook calls than 0.1.19. 7,500 generated stops are equal now on both backends.
- On WebAssembly, a process with more than 64 MB of memory in use became slower with every session, up to 100 times. Finished teams and runtimes left up to 100 KB each until the next garbage collection.
- `session.history` had the reply already while the application was still hearing its text, and a message that was added there was stored behind the reply.

**Model requests and answers**

- Some runs made one more model call than before, for example after a spent budget or in a team.
- Context sections were called again for the final answer, `resolveModel` was called more than once per request, and a message could be sent twice.
- Half of a surrogate pair in a text broke the request. Images went to models without image input.
- The final answer of a deep run could appear twice, the `assistant-replacement` event was missing, and `runTurn` removed literal text from an answer.
- Compaction lost the objective, and a failed automatic compaction was missing in the report.
- A user message that was replaced while `session.compact()` or an automatic compaction waited for its summary locked the session: no run, no compaction and no `close()` was possible any more.
- Billed usage was lost when a response broke its size limit.

**Order, reports and exported events**

- Consumers of `stream` that add input or stop the run were heard one step too late, so a tool could still run after an abort.
- Callbacks started before the last event had reached the application. A user interface could show an approval before the call that it belongs to.
- `resolveModel` was called a third time for a compaction, and the adapter was read further behind an invalid chunk.
- The `sequence` of a team snapshot counted fewer steps when nobody listened to the lead.
- Run reports lacked rows, counted operations twice or gave them the wrong status. Exported spans had the wrong parent or no end.
- Error causes were one level short, and some texts were internal.
- The span of a deep run showed the kept answer instead of the reply of the model.

**Managed teams**

- `team.team.notifySteer()` was missing, `team.lead.reset()` did not work, and `memory.render()` without a limit cut the text.
- `team.spawn()` right after `team.run()` or `team.lead.run()`, and `team.run()` while a `whenQuiet()` waits, were refused.
- The lead ran once too often: for a worker whose factory ends after the run of the lead, and at `whenQuiet()` for a message that it had answered already. It did not run for a worker that the host started during `team.run()`.
- Reports to the lead came late, twice or not at all: after `closeWorker`, during a slow tool, after a failed run, for a worker that gets more work at once, and for an interrupted first task.
- Several team calls in one reply ran one after another when they stood beside other tools, and a wait held up the others. The workers of an asynchronous `workerFactory` were made one after another, so three workers took three times as long.
- A forked worker that had to wait got the conversation of the lead from the time of the request, not of its start.
- `spawn_agents` made its checks in another order, and some refusals had other texts or codes.
- A run of the lead failed with an internal error when the first messages of all tasks of `spawn_agents` were refused. A batch whose names and ids need more than 48 KiB started all its workers instead of being refused.
- Three faults of the worker setup in managed teams: a worker of a deep lead had no step left to submit its report, a worker lost the application's tools when the code tool belonged to the lead only, and a team whose guarded tools belong to the lead only could not be created.
- A ready task on the board started a worker again that had failed. A notice for a worker that could not start at that moment (no free place, or another worker wrote to the same paths) was not kept for its next run.
- An A2A task failed when the task before it in the same conversation was canceled while the session was made. A block with an `undefined` property broke the answer of a tool of an MCP server, and an image with one arrived as text.
- Arguments of an old tool call nested deeper than 128 levels went back to Anthropic as `{}` without an error.
- A change of `session.memory` by a tool reached only the next run, so a forgotten fact was still sent. `session.memory.remember` refused further fields after the first run. Limits above 4,294,967,295 in `memory` and `compaction` made every run or every compaction fail.
- With `imageRetention` and `drop-pruned` a new image was counted against the history limit together with the old one that it replaces, so the run failed. A `history` of the application with `undefined`, a `Date` or a `Map` in a row was refused.
- `compact()` never ended when the lookup or the preparation of the model hung and its signal was aborted. A failed lookup for the budget was repeated in every step. The listener of `compaction-start` heard of it only after the summary request had started.
- Programs of the code mode: an array with own keys (a result of `match`) was refused as an argument of a tool, arguments nested deeper than 64 levels were accepted, and an `outputSchema` of an unsupported kind was missing in the catalog.
- The number of a turn was one too low after a hook had rewritten a stored prompt. A long output counted as cut off when the record of the spill store had no `retrieval`.
- `closeWorker` with a tool that ignores its signal kept the place of the worker after `closeTimeoutMs`, so a waiting task never started. `snapshot()` of a managed team listed workers that still waited in the queue.
- A run stopped calling `onEvent` after the first call that was slower than `observerTimeoutMs`, and a managed team did the same with `onWorkerEvent`. Every event is delivered again, each with its own time limit, and `wait_agents` and `whenQuiet` wait for the events of a worker.
- `workerTimeoutMs` for a task of `send_input` and `operationTimeoutMs` for a message that wakes a member started only when the member was free, so waiting in the queue was not counted. Both start when the task or the message is accepted.
- A managed team with only `skills` in `workerSessionOptions` accepted lead tools without the required worker guards and refused the first spawn instead. A role with `tools` gave a program of the worker options access to the other tools of the role.
- `progress_updates` with wrong targets or a wrong interval left the old schedule running, and the model read `5000.0` for a whole number. `task_list` with `status: null` listed all tasks instead of an error. An unknown author on the board and a task blocked by a hook had another text or class of error.
- Five small ones: `embedMany` returned a result although its signal was aborted while the cache answered for all inputs. `sandboxSpawnOptions` kept `null` for `detached` and `stdin` instead of the default, and `confinedEnv` did not read an `allow` list that is not an array. Copilot accepted `endpointOverrides` with `undefined` and failed with `tokenCache: null`. The cause of a failed Copilot token exchange lost its name and `code`. The text of Antigravity tool arguments had another order of keys and another form of numbers.
- Errors of a provider: the attempt of a refused redirect had no request id, an error with a message above 2,048 bytes ended its attempt with `INVALID_REQUEST` instead of `UNKNOWN`, and a text with many emoji between "input" and "context window" was read as `CONTEXT_WINDOW_EXCEEDED`.
- Data nested deeper than 128 levels: results of MCP tools, data and answers over A2A, and unused fields in the stream events of the four protocols arrive again. They failed with "recursion limit exceeded" or as a malformed event.
- An abort at the end of a wait: an embedding call could send a second request and then report `RATE_LIMIT`, and a failover could ask the backup account. Now no further request goes out, and the error is the one of 0.1.19.
- Two errors of managed teams: a worker factory that hangs until `spawnTimeoutMs` gives `TOOL_TIMEOUT` again, and an invalid worker name is refused before an invalid context.
- A message with `wakeup` in a team of the runtime: the receipt came only after the worker had looked up its model. Now it comes first, and closing the team at once prevents the lookup.
- A team that the application implements itself (`TeamPort`) with `filterCatalog`: a message for its member was refused, and a restored session got the tools without the filter. Both work as in 0.1.19 again. The fault existed on this branch only.
- The tool `spawn_agent` of a managed team had no deadline of its own. With a worker factory that hangs, the lead could get `TOOL_FAILED` instead of `TOOL_TIMEOUT` (8 of 200 runs). The deadline starts before the factory now, as in 0.1.19.
- The same for `spawn_agents`, `close_agent` and `wait_agents`: each has the time limit of 0.1.19 again. No wrong result was seen here, the limits were missing in the source.
- A reply of a service with an unused field that is nested very deeply or holds half of a surrogate pair was refused or read as empty. This concerned the logins of Copilot, Codex and Antigravity, the refresh and the claims of a Codex token, the lists of models, embeddings, decisions and the stream of Antigravity. Earlier tool arguments with 130 levels or more stopped a run on Gemini. All of them are read and sent as in 0.1.19 again.
- Two warnings about a budget in one step: when a `Notification` hook asked to stop at the first, the second one was not delivered. Both arrive before the stop again.
- A request exactly as large as `maxModelRequestBytes` was refused, because its abort signal counted with 12 bytes. It is sent again.
- An application that records costs itself (`RunAccountingPort`): a stop that its `usageStop` already asked for was ignored and the model was called. The run ends with `USAGE_REQUIRED` before the first call again.
- `runTurn` and `runAgent` with programs only (code mode) asked a tool registry of the application for every tool and twice for the schemas. It is asked only for the tools that are needed, in the order of 0.1.19.
- A late answer of a hook in the background was lost when the next call was another one of the same session (a direct call after a run, a run after a direct call, or a second scope). All calls of a session share the list again, and `reset` stops the running hooks as in 0.1.19.
- The event `hook-system-message` of a team worker names the worker with `agentId` and `agentType` again.
- `runTurn` and `runAgent` ignored a given `lifecycleScope`, none of its hooks ran and a tool that such a hook refuses was executed. The hooks run again, and the answer of a hook in the background reaches the next call with the same scope.
- With such a recording, a successful `onTurnEnd` hook was recorded as failed when the recording stopped the turn, and an approval of a tool was not recorded as an operation. Both are recorded as in 0.1.19 again.
- When `modelIdleTimeoutMs` ended a model stream, the report lacked the second error for the model call. `OPERATION_TERMINAL_MISSING` or `MODEL_TEARDOWN_TIMEOUT` is there again.
- A message that an `afterToolBatch` interceptor sent with `inject()` came before a message that the interceptor added itself. The order is that of 0.1.19 again, in the history and in the next request.
- An image with an unknown `detail` in a large history switched off the summary. The history is summarized first again, also in a standalone compactor in Rust.
- The error about the lock of the Codex credentials came before a lock file that opened late was closed and removed. It comes after that again.
- A script that ended without `dispose()` stayed alive until the time limit of a team message, a linked agent, `closeWorker`, a progress interval or a tool was over. These timers no longer hold the process, the ones that 0.1.19 keeps are unchanged.
- `team.maxMembers`, the slot of a worker that is woken again, the counts `busy` and `preparing`, the order of the members, and the status of the lead or a closed worker were wrong in some states.
- `dispose()` ended the lead before its workers, and reports could still arrive after it.
- The conversation id that an application sets for a worker, with `workerSessionOptions` or a factory, was replaced by a new one.
- `wait_agents` on the lean tool surface could answer without a report when the worker ended very quickly. The report came with the next request instead.

**Objects that the application keeps or changes**

- A worker whose run was refused at its start stayed `running`, and `whenQuiet()` then blocked the whole process.
- A `throw()` on the iterator of a direct run did not keep the order of reads that were still open.
- Remote members: `wait`, a link that ends, and the retention of old identities behaved in another way.
- `runtime.close()` left 71 KB per runtime behind when an exporter was registered.
- A session with `lifecycleHooks`, a managed team with hooks and every closed `AgentRuntime` stayed in memory. A server that makes a runtime per request lost 50 to 145 KB each time.
- A tool that was registered during a direct run did not reach the next request, and a callback that the application replaced during a run was still the old one.
- Subclasses and spies: overridden methods of `History` and `AgentMemory`, or a spy on `session.history` in a test, were not called or made the run fail with "Invalid agent session configuration".
- Options that a class inherits through its prototype were missing in some places.

**Hosts and tools**

- Jest and the `vmThreads` and `vmForks` pools of Vitest could not load the SDK, or every run with a tool failed.
- An ESM bundle of esbuild with the usual `createRequire` banner did not start.
- A worker thread with a memory limit of 128 MB ended, and with 64 MB the whole process.
- On WebAssembly, closing a session or a team at certain moments failed with "null pointer passed to rust".
- WebAssembly read a JavaScript file of 47 MB at the start. It takes the binary file now, and a compressed copy in bundles.

**Packages**

- Model catalogs dropped entries with half of a surrogate pair. A timeout had the wrong error class.
- An MCP server hid tool values that are not JSON. An a2a cancel could still start the model.
- On WebAssembly the last digits of numbers in results of MCP tools, in data parts of A2A messages and in the sandbox package changed, `1004.9999999999999` became `1005`. Numbers in an A2A data part reached the model in another text form.
- The sandbox accepted `NaN` as a limit.

## What is still different

### An application can notice this without doing anything unusual

| Case | 0.1.19 | New version |
|---|---|---|
| Events and callbacks | an event that was published before a callback starts has been delivered | the same, and the order of the events is the same. In these cases an event arrives earlier than before: `step-end` before the `beforeStep` callback of the next step, before the `PreCompact` hook and before the `Notification` hook of the step limit, and in `runAgent` with an asynchronous `PreToolUse` hook `tool-call` arrives when the `before` interceptor starts, not in front of it |
| Parallel tool calls with `maxToolDurationMs` | a call that ended in time can still read as `TOOL_TIMEOUT` because a slower sibling came first | it keeps its result |
| Two parallel tools that both ignore an abort | both read `TOOL_TEARDOWN_TIMEOUT` | the first one does, the second reads as cancelled |
| The history is full in the middle of a step | the part that fits is stored | the whole step is refused, so the session keeps room for the next run |
| `meta` or a value of an interceptor that JSON cannot hold | the event shows the value itself, the model reads the JSON form | both show the JSON form |
| A deep run is compacted while it confirms its answer | the summary is lost | the summary stays |
| `ledgerLimits.maxSerializedBytes` | exact size | a close estimate, so a run can stop one step earlier or later |
| Names of minified classes in error texts | `t.request is not a function` | `approvals.request is not a function` |

### Only when the application stops a run or adds input at a certain moment

The run ends in both versions with the same kind of error, and no version loses input.

| Moment | 0.1.19 | New version |
|---|---|---|
| `session.history`, `inject()` and `hasUnansweredInput()` in the listener of a `tool-result` or an `assistant-text` event | show the state at that event | the results that came together, or the next exclusive call, can already be stored. `inject()` then returns a higher number; the order of the entries is the same |
| Stop while a summary is written | the caller can get "model stream was aborted", and two more compaction events | the caller gets the own reason, and the work ends at once |
| Stop the lead of a managed team while a worker works | the lead can start once more by itself for the report of the worker | the report waits for the next run of the lead |
| Two embedding batches that run in parallel fail in different ways | the error of one of them | can be the error of the other one (3 of 2,750 generated calls) |
| Stop in the moment in which the wait before a retry, the next embedding batch or a reconnect to an MCP server ends | one more request can go out | the request can be left out |
| Stop, or a connection that breaks, while a model adapter streams | pieces that had arrived already can be dropped. A reply whose last event had arrived ends with `TRANSPORT` when the connection breaks right behind it | pieces that had arrived come before the error, so a direct consumer of the adapter can see one or two more. The complete reply counts |
| A hook that never ends and ignores the stop | the report has `HOOK_TEARDOWN_TIMEOUT` | the report has `OPERATION_FAILED`, and the hook counts as aborted |

### Only with values outside the documented types

| Case | 0.1.19 | New version |
|---|---|---|
| `toolChoice`, `nativeTools`, `interceptors` or `mode` of a wrong type | ignored or accepted until the first use | refused at the start |
| `lifecycleHooks: null` | the first run fails with an `AgentRunError` | it fails with a `TypeError` |
| A trace id that is a number | accepted | refused. `null` counts as absent in both |
| A message of a `beforeStep` hook without `role`, or with a string as `content` | sent to the adapter as it is | the run fails and names the field |
| The same message without `source` | the run fails | works |
| Invalid usage or chunks in a summary of the compaction | accepted | refused with `INVALID_MODEL_STREAM` |
| Malformed input message | the text of the JavaScript operation that failed | a text that names the field. `UserPromptSubmit` is not called for a message that the history refuses |
| An invalid answer to a question | ends the whole run | the model reads a failed call |
| A callback throws `undefined` | "runTurn ended without a turn-end event" | "undefined" |
| Invalid limits of a hook | the run fails after its first events | it fails before them |
| A sandbox policy entry without `access` | accepted, and the path then has no defined mode | refused with `SANDBOX_POLICY_INVALID` |
| A tool without `description` in code mode | a `TypeError` while the program declarations are made | works, with an empty description |
| A native search or image block of Responses or Anthropic, or a citation, with 128 levels or more | is kept | the stream ends with `MALFORMED_RESPONSE`. Text and usage that came before stay |
| A stream event of a provider with a field of a wrong type, for example `message_start` with `message: true`, or an item id that is an object | ignored, or an internal `TypeError` that reads as `TRANSPORT` | ignored when nothing depends on it, otherwise the stream ends with `MALFORMED_RESPONSE` |
| The first arguments of a Gemini tool call with 128 levels or more | the text is formatted again | the text can keep the spelling of the provider. The value is the same |

### Only in reports, logs and exported events

| Case | Difference |
|---|---|
| Order | sibling spans, the pairs of `SessionEnd` and `StopFailure`, `skill discover`, and the rows of some hooks can come in another order. Parents, times and counts are the same |
| A sibling of a parallel call whose `after` interceptor ignores the abort | reads `TOOL_ABORTED`. In 0.1.19 it reads `TOOL_TIMEOUT` when its own time was over too. The run fails with the same error |
| `eventBufferLimits.maxBytes` of 1 or 2, and `ledgerLimits` with `null` | accepted. 0.1.19 refuses them |
| A checkpoint that throws without a promise | one more `hook` operation with the status `error` |
| A call that a hook, a broker or an unreadable value cuts off | its span ends as `aborted`. In 0.1.19 it could stay open |
| A callback that ignores an abort or its time limit | 0.1.19 can add rows such as `HOOK_TEARDOWN_TIMEOUT` or a second `HOOK_TIMEOUT`, and count a nested call as `aborted`. Now the call counts as `unknown`, because nobody knows how it ends. The error of the run is the same |
| A broker that throws at a question | 0.1.19 has one more row, `LEDGER_STATE_INVALID` |
| A reply that breaks off before its first word | `message.source` of the empty message names the model, not the producer `deep-mode-invalid-marker` |
| A program whose nested call ignores the end of the program | the program reads `PROGRAM_CLOSED` before the run rejects, not after it |
| Own keys with the value `undefined` | absent, for example `value` of a tool without a result |
| The class name in `error.type` | `AgentSdkError` instead of a minified letter |
| A text block or a summary that hangs or fails | labels of single rows |
| A tool body that ignores its end | an exclusive call behind it reads as cancelled, and `after` interceptors of its siblings run when the teardown time is over |
| `Stop` and `SubagentStop` hooks of a deep run | `lastAssistantMessage` is the kept answer. In 0.1.19 it can be the marker reply of the self-check |
| `session.reset()` and `team.dispose()` | `SessionEnd` runs at another position. |
| Time limits with a fraction | the message shows whole milliseconds |
| An exporter that paused after a failed delivery | always tries again by itself. In 0.1.19 a queued event could stay until the next request, when the pause ended between two readings of the clock |
| Callbacks and objects | `isConcurrencySafe` can be called once more, Copilot reads `models` twice, completion hooks get one more field (`logger`), tools of a `toolsFor` factory have a `render` field, `lead.runtimeLimits` shows `{}` |

### Subclasses and spies

These rows concern code that replaces parts of the SDK, for example a test with spies.

| Case | 0.1.19 | New version |
|---|---|---|
| A callback, a limit or a broker that was absent when the run started and is added to the options object during the run | used from then on | used from the next run on. A callback that is replaced works at once in both |
| The `description` of a session tool changed in place during a run | the next request has the new text | the next run has it |
| Spies on methods that the class calls on itself | every internal call is seen | 58 of 1,004 observed calls are missing, nearly all of private methods |
| A subclass of `History` or `AgentMemory` that counts its calls | one number of reads | another number or order of reads. The stored content is the same |
| Getters on options and tools | read at a certain point | `permission` and `isConcurrencySafe` can be read once more |
| Text parts of a remote agent that are no strings | the error names a minified class | `TypeError` that names the field |
| A team that an application attaches to a managed team | the slot of a worker is free before the lead hears of its end | the order can be reversed, and generated team ids differ |

### Size and start

| | 0.1.19 | New version |
|---|---|---|
| core on npm (tarball) | 1.4 MB | 37.6 MB, and 21.7 MB for the native add-on of the platform |
| First import, native / WebAssembly | 170 ms | 92 ms / 169 ms |
| First run, native / WebAssembly | 35 ms | 22 ms / 77 ms |
| Memory after the first run, native / WebAssembly | 71 MiB | 92 MiB / 108 MiB |
| WebAssembly module of an edge bundle (gzip) | – | 9.0 MB |

Times and memory are medians of five starts on 2027-01-02, on a machine with other work.

- **Edge platforms with a small limit cannot run it.** Vercel Edge allows 1 to 4 MB after compression. Cloudflare Workers count 64 MiB without compression since 2026-09-04, so the module (about 30 MB) fits.
- **esbuild with `format: 'iife'`** fails for the browser build, because the module uses top-level `await`. `format: 'esm'` works.
- **Worker threads and Node before 22.14** use WebAssembly.
- **pnpm** can leave an old core behind when only one provider is updated. Update core together with its companions.

### Hosts and tools

The same application ran on the published 0.1.19 and on the new version.

| Host | Result |
|---|---|
| Node.js 24 with 27 flags (`--jitless`, `--no-addons`, `--permission`, small heaps and others), containers with 40 to 256 MB | the same. `--frozen-intrinsics` fails in both |
| Bun 1.3 | native add-on. 11 comparison scripts and the random stories give the same result as Node |
| Deno 2.9 | WebAssembly. 15 comparison scripts give the same result as Node |
| Jest 30, Vitest 3 in every pool | the same test file passes in every pool. Under Jest and the `vm` pools, 0.1.19 hands out objects of another realm, the new version does not. Jest with `jsdom` fails in both |
| Next.js 16.5, Turbopack and webpack, Node and Edge routes | builds and runs with the default configuration. 0.1.19 fails in Edge routes, because `AbortSignal.any` is missing there. On 2027-01-02 a webpack build loaded the add-on and a Turbopack build used WebAssembly. With `serverExternalPackages` both load the add-on. A deployment with `output: 'standalone'` uses WebAssembly unless the add-on is named. The [upgrade guide](../upgrading-to-rust-core.md#the-native-add-on-in-nextjs) has both settings |
| One file built with esbuild | ESM, CommonJS, with the `createRequire` banner and minified: works. The file has 13 MB instead of 0.6 MB and starts in 0.6 s instead of 0.15 s |
| Worker threads | 12 workers next to the main thread, workers that call `process.exit`, and 160 workers terminated in the middle of a run: works |
| Cloudflare Workers with a compatibility date before 2025-05-05 | these have no `WeakRef` and no `FinalizationRegistry`. Sessions and runtimes fail in 0.1.19 (`WeakRef is not defined`) and work now, but the WebAssembly memory grows by about 1 KB per run and 4 KB per closed runtime. A later date or the flag `enable_weak_ref` avoids that |
| Pages with a Content Security Policy without `'wasm-unsafe-eval'`, engines without WebAssembly (Hermes) | **do not work**: "requires a Rust runtime". 0.1.19 runs there |

### Cost of a request

See [STATUS.md](STATUS.md) and [product-benchmark.md](product-benchmark.md) for the current CPU numbers.

### Objects without work

Creating and closing an object that does nothing else, in ms of wall time, best of three rounds with 1,000 objects each on 2026-12-31, on a machine with other work:

| | 0.1.19 | Native | WebAssembly |
|---|---:|---:|---:|
| Session of an agent | 0.05 | 0.04 | 0.06 |
| Session of a runtime agent | 0.07 | 0.17 | 0.20 |
| Managed team | 0.97 | 1.38 | 1.75 |
| Team of a runtime | 0.65 | 1.94 | 2.28 |
| Runtime with one provider | 1.54 | 2.63 | 3.31 |

### Memory of a long process

Measured on 2026-12-31 with built packages (release build of 2026-12-30, Node 24.13), one run per row. RSS of the process while sessions are opened, run and closed:

| Workload | 0.1.19 | Native | WebAssembly |
|---|---:|---:|---:|
| 60 sessions of 200 steps, the model waits for the event loop once per call | 226 to 236 MB | 329 to 344 MB | – |
| 400 sessions of 30 steps, 8 at a time, 5 ms per model call | 227 to 254 MB | 301 to 350 MB | 283 to 405 MB |
| 1,200 sessions of the same kind | 246 to 288 MB | 351 to 379 MB | – |
| 60 sessions of 200 steps with a model that answers at once, without I/O | 258 to 444 MB | **1.0 to 4.5 GB**, still growing | – |

With real I/O the memory stays level, at 1.3 to 1.5 times that of 0.1.19. The last row concerns tests and benchmarks with a fake model. Closed sessions are released by finalizers. These only run when the event loop turns, and V8 does not know how much memory the add-on holds, so it sees no reason to collect. A pause of 200 ms between the sessions keeps the same work at about 460 MB.

## How to repeat it

The scripts of this check are not part of the repository. The rules that matter are in the test files named above, and they run on both versions: `node scripts/test-rust-runtime.mts native <file>` for the new build, and plain Vitest in a checkout of the tag `v0.1.19` for the old one.
