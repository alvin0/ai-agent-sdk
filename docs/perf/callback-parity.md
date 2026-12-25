# Callback parity of the Rust engine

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

These 12 cases are accepted as known differences (2026-12-24, see [STATUS.md](STATUS.md#decisions)).

| Case | TypeScript | Rust |
|---|---|---|
| `meta` of a tool is a `Date` | the run completes with the text of the date | the run fails: `meta` must be an object. An object that contains a `Date` works |
| A model adapter yields `undefined` or `null` | the run rejects with a `TypeError` | the run ends with the reason `error` and the code `INVALID_MODEL_STREAM` |
| A chunk of a model adapter has a getter that throws | the run ends with the reason `error` | the run rejects with the thrown error |
| An outer `around` hook, or `parse` of a tool that a program calls, throws a revoked proxy | the run rejects | the model reads a failed tool result |
| The user input broker answers with a value that JSON cannot hold | the run rejects with `LEDGER_LIMIT_EXCEEDED` | the model reads a failed tool result |
| The `beforeStep` hook of a worker rejects without a reason | the worker counts as completed, with `succeeded: false` | the worker counts as failed, with an error text |

## Same outcome, other details

| Case | TypeScript | Rust |
|---|---|---|
| A hook, an interceptor or the approval broker ends the run during a tool call | the span of the call stays open | the span ends as `aborted` |
| A lifecycle hook stops the run, or a callback gives an invalid reply | in some cases the span of the call ends as `error`, and no `turn-end` or `agent-end` follows | the span ends as `aborted`, and both events follow |
| A lifecycle hook adds a system message to a prompt or a tool call | the message comes before `agent-start` or `tool-call` | the message comes after it |
| `rewritesArguments` or `parse` of a tool throws a value that nobody can read | no `tool-call` event | the event is sent before the error |
| A broker throws, or gives no promise | no `user-input-request` or `approval-request` event | the event is sent before the call |
| The approval broker answers without a promise | the text of the failed `.catch` call | a valid answer counts. Any other value gives `INVALID_APPROVAL_DECISION` |
| An inner `around` hook returns a malformed result | an outer hook sees the value, and the check fails after it | the check comes first, so an outer hook can recover |
| A tool result has fields that the contract does not name, for example `error.extra` | the fields stay on the result | the fields are dropped |
| A failed result of an `around` hook has its own content | the content stays | the model reads `[code] message` |
| `meta` or `value` holds `undefined`, `NaN` or an object with `toJSON` | the event shows the value itself, the history its JSON form | both show the JSON form |
| `spillStore.save` returns an object without a locator | the text says that "undefined bytes" are saved | the output counts as not saved |
| `validateOutput` throws | the span of the model call ends as `error` | it ends as `success`, because the model call itself was correct |
| A callback throws `undefined` | "runTurn ended without a turn-end event" | "undefined" |
| A field of a reply has a wrong type, or a history message has a wrong shape | the text of the JavaScript operation that failed, with minified names | a text that says which type was expected, or names the field. It never repeats the value |
| `report.operationCounts.hook` with `lifecycleHooks` | also counts the internal adapters of the SDK | counts the hooks of the user |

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
| `lifecycleHooks: null` for a session | the first run rejects | `createSession` throws a `TypeError` |
| `compact` with options that are no object, for example `1` | the options are ignored | `compact` rejects with a `TypeError` |
| `eventBufferLimits.maxBytes` below 1,500 bytes, and `run` instead of `stream` | the run rejects with `LEDGER_LIMIT_EXCEEDED` | the run completes, because `run` keeps no events. `stream` checks the limit as before |
| `maxSerializedBytes` of the ledger | the exact size | an estimate that is close to it, so the run can stop one step earlier or later |
| A run stops at `maxToolCalls` | the report counts the turn as `aborted`, and running parallel calls as `unknown` | the report counts the turn as `error` and leaves these calls out. The same calls run, and the error is the same |
| A model response over 16 MiB | the run ends with `LEDGER_LIMIT_EXCEEDED` | the run ends with `AGENT_RUN_FAILED` |
| A model adapter throws an error with the code `ABORTED`, but nobody aborted the run | one error row in the report | one more row with the code `ABORTED` |
| A usage chunk is invalid and only partly readable | the call record keeps the readable part | the call record has no usage |
| A direct call of an adapter outside a run | the context has `observation`, `scope` and a default `resource` | these keys are missing |
| A run that is refused while a program or an asynchronous child still works | rejects at once | waits for the child, then rejects |
| The run after a refused run | the hooks get `SessionEnd` and a new `SessionStart` | the session goes on, and the hooks get neither |
| Tool calls that a refused run leaves open, as the next run sees them | "the call was cancelled", in the order of the calls, with the notes about repeated calls and the interrupted request | "the previous tool call was interrupted before a result was recorded", before the other results, without these notes |
| The observer of a run gets `agent-start` | before the first model request, so an input that it injects is part of this request | after the first request has started, so the input is part of the next request |
| An iterable of `tools` | each tool is checked before the next one is read | the iterable is read to its end first, so an iterable without an end does not return |
| `operationCounts` of a refused program | the exact count | another count |
| A program starts a second call while one runs | the refusal of the second call comes first | it comes after the result of the first call |
| An `around` hook returns a result with values that JSON cannot hold | the next hook sees the values | the next hook sees their JSON form |

## Options that are objects of a class

An option can be an object of a class. Its methods and accessors are then on the prototype, and a method needs its own object as `this`. A script puts five kinds of objects into 33 places of a session, a run and a team, 165 cases, and compares the calls with TypeScript. Until int58 28 of 120 such cases differed, all of them since int32y. None gave an error: a hook was just not called. int59 fixed them:

- The `hooks` of a class run. TypeScript calls `beforeStep` and `onRequestError` of such an object, and `afterToolBatch` only in a session with `lifecycleHooks`. Rust does the same.
- The handlers of `lifecycleHooks`, `onEvent` and `signal` of a run, `usagePolicy`, `imageRetention`, the fields of an agent definition and all options of a managed team can come from a prototype.
- `beforeStep`, a lifecycle handler, `onWorkerEvent` and the worker factories get the object of the caller as `this`. Before, a hook such as `beforeStep() { this.count++ }` failed, because `this` was a frozen copy.
- A role of a team, and its `team` options, can have fields that the SDK does not know. Before, the team refused them.

`class-options.spec.ts`, `team-observers.spec.ts` and `team-wakes.spec.ts` hold these rules, and pass on the TypeScript sources too. Three differences are left:

- A chunk of a model adapter needs its fields as own properties.
- `leadSessionOptions` of a team needs `hooks` as an own property. TypeScript also reads an accessor of a class.
- `workerSessionOptions.hooks` can be an object of a class. TypeScript copies the object and loses its methods, so it calls no hook of the workers.

## Teams

The comparison of team workers also showed differences that int56 did not make. They are the same in int32y, the base of the migration. The rows marked **fixed** are equal since int56, or since the step that the row names. The others are open.

| Case | TypeScript | Rust |
|---|---|---|
| The setup of a worker fails, for example because `workerSessionOptionsFactory` throws | the worker leaves the team, and its name is free | **fixed:** the same. Until int55 the worker stayed as `failed`, and a second `spawn` with its name was refused |
| A worker gets two tools with one name | the last tool wins | **fixed:** the same. Until int55 the setup failed with `DUPLICATE_TOOL` |
| A worker of `spawn_agents` with `join: true` waits in the queue, and its setup fails | the coverage lists it under `failed` | **fixed:** the same. Until int55 the coverage listed it only under `deficit` |
| Somebody closes a worker while the lead's `spawn_agent` call waits for its setup | `closeWorker` rejects with "unknown managed worker" | **fixed:** the worker closes, and the call of the lead ends with "worker setup cancelled". Until int55 the lead's run did not end |
| The lead waits for a worker that is in the queue or in its setup, sends it input or closes it | `unknown worker` | the call works. If the setup fails, a wait ends without a result for that worker |
| A worker ends while others are in the queue | the lead reads "All workers settled — synthesize now" | the lead reads the names of the remaining workers |
| The team is disposed during a run of the lead | the run rejects with "managed agent team disposed" | the run rejects with "Agent session closed" |
| Order of the team events of a spawn | `spawn-requested`, `member-attached`, `message-accepted`, `member-started`, `spawn-accepted` | `member-attached`, `message-accepted`, `spawn-requested`, `spawn-accepted`, `member-started` |
| Events of a failed setup | `spawn-requested`, `spawn-rejected`, `spawn-failed`, `slot-released` | also `member-attached` and `message-accepted` before them, and `worker-settled` |
| `member-attached` of the lead, and `member-closed` when a team is disposed | sent | not sent |
| A run that the team starts itself, because a message reached an idle member or a worker reported | only `team.onAgentEvent` gets its events, between `member-run-start` and `member-run-end`, `member-run-error` or `member-run-cancelled` | **fixed in int59:** the same. Until int58 the lead's `onEvent` or `onWorkerEvent` got the events too, so an application saw them twice, and the lead and the workers had no `member-run` events |
| `team.operationTimeoutMs` for such a run | cancels the run. A run of the lead that waits for it returns the last answer | **fixed in int59:** the same. Until int58 the option had no effect here, and a model that never answered kept the team busy for ever |
| `model`, `outputFormat` and other options of `team.run` | hold for the first run of the lead | **fixed in int59:** the same. Until int58 the later runs of the lead got them too |
| `team.cancel` of the lead or of an attached session during such a run | returns after the run has ended | **fixed in int59:** the same. Until int58 it returned earlier, and the next `team.run` was refused |
| A message run of a worker is cancelled | the lead reads nothing | **fixed in int59:** the same. Until int58 the lead started a run for the report. One difference stays: `workers()` shows the worker as `failed`, TypeScript keeps its last status |
| `team.steer`, then `team.run` in the same tick | the new run also reads the message | **fixed in int59:** the same. Until int58 `team.run` was refused |
| A listener of `member-run-start` starts a run of the same lead | its run goes on | both runs are refused |
| The lead's next run and the last events of the worker that caused it | the events of the worker come first | `member-run-start` of the lead can come before the last event of the worker |
| `members()` and `member-attached` | local members have `protocol: "in-process"`, the lead has the `outcome` of its last run, and the lead stays in the list after `dispose` | no `protocol`, no `outcome` for the lead, and an empty list after `dispose`. A new worker is `pending` in its event, not `idle` |
| `workers()` while the setup of a worker runs | does not contain the worker | contains it as `running` |
| Two workers end in the same moment, one with an error | the lead reads the failed one first | the lead can read the other one first |
| `get_agent_result` and the tools of the legacy surface | indented JSON, with `"protocol": "in-process"` | compact JSON without `protocol`, and another order of the keys |
| Worker options with a wrong type, for example `history: "x"` or `interceptors: [null]` | in some cases accepted until the first run, otherwise a `TypeError` | in some cases refused earlier or accepted, with another text |
