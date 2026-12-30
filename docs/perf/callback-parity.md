# Callback parity of the Rust engine

> The later and wider comparison with the published 0.1.19 is in [upgrade-check-0.1.19.md](upgrade-check-0.1.19.md). It made some rows equal that stood here before, and they are gone from the tables. The numbers under [Result](#result) are from int56 and int57. Where the two documents differ, the upgrade check holds. This document stays the reference for unusual values in callbacks and for managed teams.

User callbacks can return or throw any value: an instance of a class, a promise that rejects with a string, a proxy that nobody can read. int56 and int57 compare what the Rust engine does with such values, with the options of a run and with the ways a model call can end, against the published TypeScript (`65bdc1d`).

## How it was checked

- **Case generator.** Two scripts put every kind of value into every callback of a run, one callback at a time: 8,418 cases for the callbacks of a session (tools, interceptors, hooks, approval, broker, memory, spill store, children of a program) and 1,155 cases for runtime memory and team workers. Each case records the outcome, the error, the history, the events and the spans. The TypeScript run gives the expected record.
- **Probes.** Smaller scripts compare the calls of a program with approvals, hooks and cancellation, calls that arrive after a program or a session has ended, the error that a lead reads about a failed worker, and nested values such as dates and maps.
- **Options.** A third script runs 5,742 single values for the options of a session and of a run, and 6,105 pairs of them. The results are under [Options, caps and reports](#options-caps-and-reports).
- **Ways a model call can end.** Further scripts end, refuse, break off and abort a model call at every step, alone and with retries, and compare the run error, the report, the events and the spans.
- **Specs in the repository.** `callback-values`, `callback-decisions`, `callback-reads`, `callback-programs`, `callback-teams`, `public-options`, `run-failure-errors`, `model-call-record`, `model-call-abort` and `provider-failure-record` in `tests/unit/rust-host` keep the results that matter. They pass on the TypeScript sources too.
- **Reviews.** Six independent reviews (9 to 14) read the change. All their findings are fixed or listed below. Reviews 11 to 14 found differences that the generator can't produce, for example a getter that gives another answer at each read, two workers that reply in the same moment, or a call that names a worker whose setup fails.

## Result

| | Session callbacks | Memory and team workers |
|---|---:|---:|
| Cases | 8,418 | 1,155 |
| Same record as TypeScript | 7,263 | 1,154 |
| Same outcome, only a minified name in an error text differs | 204 | 0 |
| Same outcome, another text, event or span | 940 | 0 |
| Another outcome | 11 | 1 |
| Native and WASM differ | 0 | 0 |

"Same record" ignores the order of the keys inside an object. Rust writes the keys of some objects in another order, for example `{code, message}` for the error of a tool result where TypeScript writes `{message, code}`. The 204 cases with a minified name come from `render` and from hooks that replace the content of a result: the published TypeScript says `t.reduce is not a function`, Rust says `content.reduce is not a function`, which is the name in the TypeScript source.

The generator does not cover messages with a wrong shape, because a message is built with `createMessage`. A probe of 80 such messages gave these differences:

| A `beforeStep` hook proposes a message | TypeScript | Rust |
|---|---|---|
| without a `source` | the run rejects with a `TypeError` | the model gets the message |
| without a `role`, or with a string as `content` | the model adapter gets the invalid message | the run rejects and names the field |

A message without an `id` works in both, and so does the next point: a run that starts with a value that is no user message rejects with an `AgentRunError` and a report. Until int55 the caller got a plain error, with the code `GenericFailure` on native and without a code on WASM. One detail differs: the report counts the refused run as one failed turn, TypeScript counts no turn.

No case hangs, and a session accepts the next run and closes after every case.

## Another outcome

The generator found 12 cases. They were accepted as known differences on 2026-12-24, see [STATUS.md](STATUS.md#decisions). int61 made four kinds equal: a chunk of a model adapter with a getter that throws, a chunk that is `undefined` or `null`, an `around` hook that throws a revoked proxy, and a `beforeStep` hook of a worker that rejects without a reason.

| Case | TypeScript | Rust |
|---|---|---|
| `meta` of a tool is a `Date` | the run completes with the text of the date | the run fails: `meta` must be an object. An object that contains a `Date` works |
| `parse` of a tool that a program calls throws a revoked proxy | the run rejects | the model reads a failed tool result |
| The user input broker answers with a value that JSON cannot hold | the run rejects with `LEDGER_LIMIT_EXCEEDED` | the model reads a failed tool result |
| The user input broker gives an answer that does not fit the questions, in a session of a runtime (found on 2026-12-31) | the run rejects with `TOOL_FAILED`, the report is `unknown` | the model reads a failed tool result, the report is `success`. A session without a runtime goes on in both, only the report differs in the same way |

## Same outcome, other details

| Case | TypeScript | Rust |
|---|---|---|
| `rewritesArguments` or `parse` of a tool throws a value that nobody can read | no `tool-call` event | the event is sent before the error |
| A model adapter yields `undefined` or `null` | the span of the model call stays open | it ends as `aborted` |
| An `around` hook throws a revoked proxy | no `tool-result` event before the error of the run | the event is sent |
| The user input broker throws | no `user-input-request` event | the event is sent before the call |
| The approval broker answers without a promise | the text of the failed `.catch` call | a valid answer counts. Any other value gives `INVALID_APPROVAL_DECISION` |
| `meta` or `value` holds `undefined`, `NaN` or an object with `toJSON` | the event shows the value itself, the history its JSON form | both show the JSON form |
| A callback throws `undefined` | "runTurn ended without a turn-end event" | "undefined" |
| A field of a reply has a wrong type, or a history message has a wrong shape | the text of the JavaScript operation that failed, with minified names | a text that says which type was expected, or names the field. It never repeats the value |

## Reads

The SDK reads a value of a callback as often as the TypeScript did where a getter can show the difference:

- The words of a decision are asked in the order of the TypeScript, one read for each. If the answers of a getter differ, the read that refuses a call counts.
- The reason of an `ask` decision is read again for each `permission` hook, for the approval broker and for the text of the refusal. A session with `lifecycleHooks` reads it once more.
- When a `PreToolUse` hook asks for an approval, the decision of the interceptor is asked for `allow` first.
- The decision of a `permission` hook that replaces the arguments is read after the review of the new arguments, so the review can still withdraw it.
- Only the decision of the outermost `before` hook is read. An inner decision goes to the outer hook as the same object.
- `onRequestError` retries only for the string `"retry"`.
- `messages` of a terminal hook is not read when the turn cannot continue.
- The span of a child call shows the argument text of the call.

## Options, caps and reports

The first gate of int56 failed on four real regressions, and none of the callback scripts had shown them. The scripts for options and for the end of a model call were written after that. int57 fixed what they found:

- **Caps:** the output limit of a model call and the caps of `ledgerLimits` hold again, also for the calls of a program.
- **Record of a model call:** a call that is refused before it is sent, that ends without a finish chunk, that breaks off, or that is aborted has the same status, attempts, text and usage as in TypeScript. This includes retries that are still open.
- **Errors:** the run error carries the HTTP status and code of the provider again, and a broken connection no longer shows internal text.
- **Policies:** a policy that throws, or that answers with an unreadable value, ends the run with the same error.

These differences remain:

| Case | TypeScript | Rust |
|---|---|---|
| An option has a wrong type | in some cases accepted until the first use, otherwise the text of the JavaScript operation that failed | refused, accepted or named with another text |
| `tools` of a session is an array-like object without an iterator, or `contextSections` is an iterator | `contextSections` with a `map` method of its own is accepted | refused with a `TypeError`, equal on native and WASM. Every iterable of tools works since int59 |
| `lifecycleHooks: null` for a session | the first run rejects with an `AgentRunError` | the first run rejects with a `TypeError` |
| `maxSerializedBytes` of the ledger | the exact size | an estimate that is close to it, so the run can stop one step earlier or later |
| A usage chunk is invalid and only partly readable | the call record keeps the readable part | the call record has no usage |
| A run that is refused while a program or an asynchronous child still works | rejects at once | waits for the child, then rejects |
| `operationCounts` of a refused program | the exact count | another count |
| A program starts a second call while one runs | the refusal of the second call comes first | it comes after the result of the first call |

## Options that are objects of a class

An option can be an object of a class. Its methods and accessors are then on the prototype, and a method needs its own object as `this`. A script puts five kinds of objects into 33 places of a session, a run and a team, 165 cases, and compares the calls with TypeScript. Until int58 28 of 120 such cases differed, all of them since int32y. None gave an error: a hook was just not called. int59 fixed them:

- The `hooks` of a class run. TypeScript calls `beforeStep` and `onRequestError` of such an object, and `afterToolBatch` only in a session with `lifecycleHooks`. Rust does the same.
- The handlers of `lifecycleHooks`, `onEvent` and `signal` of a run, `usagePolicy`, `imageRetention`, the fields of an agent definition and all options of a managed team can come from a prototype.
- `beforeStep`, a lifecycle handler, `onWorkerEvent` and the worker factories get the object of the caller as `this`. Before, a hook such as `beforeStep() { this.count++ }` failed, because `this` was a frozen copy.
- A role of a team, and its `team` options, can have fields that the SDK does not know. Before, the team refused them.

`class-options.spec.ts`, `team-observers.spec.ts` and `team-wakes.spec.ts` hold these rules, and pass on the TypeScript sources too.

## Embeddings

Since the embedding slice (2026-12-29) TypeScript reads the vectors and options once and hands facts to the core. Results, errors, events, retries and the order of calls are equal to 0.1.19 in 426 tests on each backend and 827 tests that also pass on 0.1.19. Two differences are left, and an application can only see them with a getter or a `Proxy` of its own:

- A model handle reads each vector of a provider once. 0.1.19 read some fields again in each phase. A `Proxy` that counts the reads, or gives another value the second time, shows it. The check of a batch outside a model handle still reads in phases.
- A cached entry that belongs to another embedding space is refused as before, but a getter on its `values` may run first.

## Teams

Reviews of managed teams found differences that the generator can't produce. Most of them are as old as int32y, the base of the migration. int60 and int61 compare managed teams with TypeScript in scripts that run the same story on both sides and compare the model requests, the results, the events and the errors. The last of these scripts makes up random stories on a virtual clock. Of its last 3,400 stories 117 differ, and each of them belongs to a row of this table.

### What still differs

| Case | TypeScript | Rust |
|---|---|---|
| Order of what happens at the same time: the next model request of the lead and the start of its new worker, the report of a worker and the end event of its run, two members that work in parallel | fixed by the promises of the implementation | the same events and requests, sometimes in another order |
| A call about a worker that the same reply starts, when a factory makes the worker | "unknown A2A member", "unknown worker" or "unknown dependency" | the call waits for the worker and works |
| A message to a worker in the same reply that starts it | a request of its own | part of the first request |
| A worker that has reported and works again | the notice does not name it under `remaining`, and can say "All workers settled" | the notice names it |
| The host wakes a worker at the end of its task while a `send_input` waits | the lead never reads the result of the run in between | the lead reads it |
| The last report of a team | the lead can run twice for it | the lead runs once |
| A batch or a message that goes over `team.maxMembers` | the coverage can list a queued worker under `failed`. A refused message stays in the inbox of the worker | the worker counts as `pending`, and the message is dropped |
| A team call with wrong arguments beside other calls | runs alone | runs beside them |
| `whenQuiet()` after a failed run of the lead | rejects at once | can reject only after the next run |
| A report about a worker that is closed in the same moment, because the run of the lead failed or the team ends | `notice-delivered` with `injection` | with `mailbox`, and one more `message-accepted` |
| `busy` and `preparing` of `spawn-rejected` when two spawns overlap | the first worker counts as `busy` | it can still count as `preparing`. The sum is the same |
| `SessionEnd` of the lead when a team is disposed during a run | before the run rejects | after it |
| `detach()` of a finished worker, `toolsFor()` after `dispose`, or a name that is not in the team | accepted, or an error text | in part refused, or another error text |
| `workerFactory` or `workerSessionOptionsFactory` answers a queued worker with a promise that is already resolved | a busy lead can read the worker under `remaining` | the notice does not name it yet |
| `run` ends with an abort while a worker answers a later message | the worker leaves `members()` shortly after the error | it has left when the error arrives |
| `team.team.dispose()` instead of `dispose()` of the managed team | clears the list of members, and the workers go on | ends the managed team too |
| A message to a team that is disposed | an error text | another error text |
| `sendMessage` without a request (`undefined`) | the text of the JavaScript operation that failed | another error text |
| A shared team with its own `sendMessage` passes on a changed copy of a report | the report waits for the next run of the lead | the team starts a run of the lead for it |
| A lead with a `beforeStep` hook in a shared team with its own `sendMessage` | reads a report before its next request | reads it at the end of its turn |
| `onWorkerEvent` sends a message to the worker at `turn-end` or `agent-end` of its run | a lead that waits for the worker gets both results together | the lead gets the first result, and a report about the second one, so it can make one more request |
| The `onTurnEnd` hook of the lead returns a wrong message while a report arrives | the timeline has `lead-woken` before the error | the timeline has only the error |
| `dispose` while the lead answers a message, and a call of `whenQuiet` waits | `whenQuiet` never returns, and the run has no end event | `whenQuiet` returns, and observers get `member-run-cancelled` |
| Worker options with a wrong type, for example `history: "x"` or `interceptors: [null]` | in some cases accepted until the first run, otherwise a `TypeError` | in some cases refused earlier or accepted, with another text |

### What int60 made equal

- **Who is in the team.** A worker that waits in the queue or for its setup is not in `workers()` or `members()`, and no tool and no method can address it. Observers get `member-attached` and the message with its task when it joins. A failed setup shows only the attempt.
- **What the lead reads.** The names of the workers that are still at work, reports in the order of TypeScript when two workers end together, a report about each cancelled worker, the coverage of a batch in the last request, and the texts of the tools of the legacy surface.
- **How a run of a worker counts.** The task, an input of the lead and a message have three different rules for a run that fails, stops at the token limit or gives no text. The events of a run that a message started carry its response.
- **When the lead fails.** The failure of a run that the team started stays until the next good run, and the lead goes on with the other workers.
- **When the lead yields.** Also after a run that ends at the token limit, with a tool that concludes the turn, or with an error that the provider returns.
- **Model calls.** Some teams made one more call for the lead or a worker than TypeScript.
- **Abort in a hook.** A hook that ends the run gets the same time for its clean-up, and the run gives the same error.
- **`dispose` during a run.** The caller gets the reason of the `dispose`. Before, a run that waited for its workers returned the answer of the lead as if the work were done.
- **A listener of `member-run-start`** can start a run of the same lead. Before, both runs were refused.
- **Consumers that react to an event.** A consumer of `stream`, `onEvent`, `onAgentEvent` or `onWorkerEvent` can add input or stop the run, and this counts before the run goes on. Before, the reaction could come one request too late, and a tool could still run after an abort. The run never waits for a slow consumer.
- **Input at the end of a turn.** A message that arrives during the last answer of a `deep` agent, or while a stop hook works, is read in the same turn. Before, the run skipped a hook or made one more model call.
- **Waiting for a report.** The lead does not write its final answer while a report is still on its way to it.
- **A shared team with its own `sendMessage` or `cancel`.** Every message of the team goes through it. An error, a promise that stays open and a `cancel` that never returns have the same effect as in TypeScript.
- **`team.cancel` of a worker** stops only a run that a message started. Before, it also stopped the task of the worker.
- **Checks and errors of `sendMessage`, `collaboration.send` and `cancel`.** The same calls are refused, with the same error.
- **Views.** `members()` has `protocol`, the `outcome` of the lead, and the last members after `dispose`. A cancelled message run keeps the last status of its worker.

int61 made the rest equal: the faults are listed under "Managed teams" in the [upgrade check](upgrade-check-0.1.19.md#faults-that-were-found-and-fixed).

These specs hold the rules, and pass on the TypeScript sources too: `upgrade-team`, `upgrade-team-replies`, `upgrade-team-reports`, `upgrade-team-limits`, `upgrade-team-factory`, `team-delivery`, `team-outcomes`, `team-queue`, `team-dispose`, `team-roster`, `team-collaboration-flow`, `team-custom-delivery`, `team-lead-input`, `turn-end-input`, `stream-reactions`, `hook-abort` and `run-team-setup-failure`.

### What int56 to int59 made equal

- A worker whose setup fails leaves the team, and its name is free. The coverage of a batch lists it under `failed`.
- A worker can get two tools with one name. The last one wins.
- Only `team.onAgentEvent` gets the events of a run that the team starts itself, between `member-run-start` and the event of its end.
- `team.operationTimeoutMs` cancels such a run.
- `model`, `outputFormat` and the other options of `team.run` hold only for the first run of the lead.
- `team.cancel` returns after the run has ended.
- `team.run` in the same tick as `team.steer` also reads the steered message.
