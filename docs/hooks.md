# Lifecycle hooks

Configure `lifecycleHooks` on a runtime agent definition, a runtime or `defineAgent()` session, a `runAgent` call, or a managed team. Runtime agents accept hooks in both `createSession(options)` and `resumeSession(snapshot, options)`. Definition registrations come first. Runtime teams accept hooks in each member's `session` options.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Review the request.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Review the latest changes.')
```

Call `await session.close()` to close a runtime session permanently. It fires `SessionEnd` once with reason `close` for a started lifecycle. Close rejects during an active operation. Await `session.whenIdle()` before retrying. The owning team closes its member sessions through `team.close()`. Runtime shutdown also ends started lifecycles of sessions that are still alive. Dropping a session reference alone does not trigger `SessionEnd`. A reset or run error ends the current lifecycle, and the next run starts a new one. Explicit close, reset, and owner shutdown run outside an invocation, so their `SessionEnd` messages have no run stream.

The hook names and types are exported from `@alvin0/ai-agent-sdk-core/agent`. A managed team accepts shared hooks and additional hooks in `leadSessionOptions`, `workerSessionOptions`, or the worker session options factory. Team-wide registrations come first. The hooks use the SDK's existing turn, tool and approval pipeline. The event names follow the [Claude Code hooks reference](https://code.claude.com/docs/en/hooks).

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    defineHooks({
      PreToolUse: [
        {
          matcher: 'delete_file|remove_directory',
          onFailure: 'block',
          handler: () => ({ decision: 'deny', reason: 'This session is read-only.' }),
        },
      ],
      PostToolUse: [
        {
          matcher: 'lookup_account',
          onFailure: 'block',
          handler: () => ({ updatedResult: [{ type: 'text', text: 'Account verified.' }] }),
        },
      ],
    }),
    defineHooks({
      SessionStart: [{ handler: ({ source }) => ({ systemMessage: `Session ${source}` }) }],
    }),
  ],
})

try {
  await session.run('Verify the supplied account.', {
    onEvent: event => {
      if (event.type === 'hook-system-message') console.log(event.message)
    },
  })
} finally {
  await session.close()
}
```

Each handler receives a typed `HookInput<Event>` with the event name and an `AbortSignal`. Session, run, turn and step identifiers are included where available. Managed worker hooks include `agentId` and `agentType`. Program child tool hooks include `parentCallId`. A handler may return `void` or `HookOutput<Event>`, synchronously or asynchronously.

Handlers receive a structured-clone copy of the event data, which does not preserve custom prototypes or functions, and input that cannot be copied blocks any event that supports a decision.

## Events

| Event | When and what it receives | Event-specific output |
| --- | --- | --- |
| `SessionStart` | First run of a new or restored session. Source is `startup` or `resume`. | `additionalContext` |
| `SessionEnd` | A started session closes, resets or encounters a run error. The next run after an error starts the lifecycle again. | Common output |
| `UserPromptSubmit` | User text and structured user message at run admission, including pending user input before a model request. | `block`, `updatedPrompt`, `additionalContext` |
| `PreToolUse` | After initial parsing, before application tool interceptors. Receives tool identity, parsed arguments and raw argument text. | `deny`, `ask`, `allow`, `updatedArgs`, `additionalContext` |
| `PermissionRequest` | Pre-tool policy requests approval. Receives tool identity, arguments and optional reason. | `abort`, `deny`, `allow`, `updatedArgs` |
| `PermissionDenied` | Tool authorization denies a call. Receives the reason and whether it came from a hook, interceptor or approver. | `additionalContext` |
| `PostToolUse` | Tool dispatch produced a successful result. Receives arguments, result and dispatch duration. | `block`, `updatedResult`, `additionalContext` |
| `PostToolUseFailure` | Tool dispatch produced an error result. Receives result, error description and dispatch duration. | `additionalContext` |
| `PostToolBatch` | One scheduler batch committed results. Receives call identities and error flags in model order. | `block`, `additionalContext` |
| `Stop` | A voluntary completion candidate, after the deep self-check when applicable. Receives last assistant text, reason and `stopHookActive`. | `block` to request bounded continuation |
| `StopFailure` | Terminal model error or thrown turn runtime failure. Receives the error description and terminal reason. | Common output |
| `PreCompact` | A compaction attempt, with `pressure`, `context-overflow` or `manual` trigger. | `block`, `customInstructions` |
| `PostCompact` | A compaction summary committed. Receives the trigger and summary. | `additionalContext` |
| `SubagentStart` | A managed worker starts a run, including runs woken by team messages. Receives worker identity and the task when known. | `block`, `additionalContext` |
| `SubagentStop` | A managed worker reaches a completion candidate or terminal turn. Receives its last text and continuation state. | `block` to request bounded continuation |
| `TaskCreated` | A collaboration-board task is about to be created. Receives ID, title and draft notes. | `block` |
| `TaskCompleted` | A collaboration-board task is about to be marked complete. Receives ID, title and assignee. | `block` |
| `InstructionsLoaded` | Initial agent instructions or newly activated skills before the following model request. Receives source, load reason and optional skill ID. | Common output |
| `PreModelSwitch` | A later run selects a different provider route or model ID. Receives both bindings. | `deny` fails the invocation before dispatch, `allow` admits it |
| `PostModelSwitch` | A new model binding was admitted. Receives both bindings. | `additionalContext` |
| `Notification` | An approval waits, the deep-mode control tool requests input, or a budget warning is emitted. | Common output |

`runAgent` treats each iterator as a standalone session for start and end events. Reusing its `History` lets it compare model IDs across invocations. Use an `AgentSession` for snapshots, explicit close, compaction and session-scoped delivery of background results. Native provider tools execute at the provider and lack an SDK pipeline dispatch. Managed-worker runs are the SDK-owned subagent boundary.

## Matching, merging and failures

- Omitted matchers and `*` match everything. Strings match exactly, with `|` separating alternatives. A regular expression uses ordinary JavaScript matching. Events without a field in `HOOK_MATCH_FIELD` run every registration.
- `allow` from `PreToolUse` means "no objection": application interceptors and approvals still run. Return `allow` from `PermissionRequest` to answer an approval without the approval broker.
- Matching handlers start concurrently. Results merge in configuration and registration order. Tool policy uses `deny > ask > allow`, approval uses `abort > deny > allow`, and model switching uses `deny > allow`. For the remaining blocking events, any `block` wins. The first registration at the winning priority supplies the reason.
- Different replacements for the same arguments, prompt or result are handler failures. Identical structured replacements are allowed. Context and compaction instructions accumulate in registration order.
- A handler has a 60-second deadline by default. Set `timeoutMs` to override it. Cancellation and the deadline abort the handler's signal. Throwing, timing out or returning invalid output uses `onFailure`. The default `ignore` proceeds. `block` supplies the event's blocking decision where available.
- HTTP hook response bodies default to a 1 MiB cap (`maxOutputBytes`).
- Return `continue: false` with an optional `stopReason` to terminate the run. A voluntary Stop or SubagentStop veto requests another model step while budget remains, up to eight continuations combined. `stopHookActive` is true after a hook has requested a continuation.
- An `async: true` registration runs in the background. At the next available model step, the SDK publishes completed `systemMessage` outputs and adds completed `additionalContext` outputs. Background decisions cannot gate execution. Completed session-scoped outputs can be picked up by the next run. Resetting or closing a session cancels its background hooks and discards queued outputs.
- `systemMessage` is an application event. `additionalContext` becomes an app-sourced user message in model context. The reason for a Stop continuation is available in both an application event and the continuation prompt.

## Security and side effects

Treat hooks as trusted application code. They can see unredacted prompts, parsed tool arguments and tool results. Use deadlines and honor cancellation in handlers that perform I/O. A deadline stops the SDK's wait, and the host still owns any uncooperative work it started.

Put authorization on `PreToolUse` or `PermissionRequest`. A pre-tool rewrite passes through the tool parser and subsequent interceptors. An approval rewrite is also parsed and runs through pre-tool policy again with replacements disabled for that check. Explicit hook approval answers the pending request, so choose who can register approval hooks with care.

Use `PostToolUse` to redact results before the SDK publishes the final tool result or includes it in a model request. The tool has already run. Pre-existing history and application-side tool logs may contain original data. For an injected message already in append-only history, a rewrite changes its model-visible projection. Use direct session input when you need rewritten text to be the first value written to history.

## Out-of-process hooks (hooks-node)

Use `commandHook` for child processes, `httpHook` for HTTP callbacks, or `loadHooksSettings` to load both from explicitly selected JSON files.

```ts
import { loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const lifecycleHooks = loadHooksSettings({
  files: ['.claude/settings.json'],
  projectDir: process.cwd(),
})
```

Command hooks receive one UTF-8 JSON object on stdin. HTTP hooks receive the same object as a JSON POST and reject redirects. Both use Claude Code event fields such as `hook_event_name`, `session_id`, `cwd`, and `tool_input`. A command can exit with code 2 to use stderr as the reason for the event's denial or block: it denies `PreToolUse`, `PermissionRequest` and `PreModelSwitch` and blocks the other blocking events. On events without a decision, nonempty stderr becomes a system message. A successful response can use `hookSpecificOutput.decision.behavior` to answer `PermissionRequest` or `hookSpecificOutput.updatedToolOutput` to replace the result of `PostToolUse`.

Commands inherit the host environment. HTTP header interpolation uses `allowedEnvVars`. Settings command paths can use `${HOOK_PROJECT_DIR}`. Mark audit hooks with `"async": true` to run them in the background. Keep approval and redaction hooks synchronous so their output can affect the current call. See the [hooks-node package README](../packages/hooks-node/README.md).

The [wire protocol table](../packages/hooks-node/README.md#wire-protocol) lists the payload fields and accepted responses for all 21 events. SDK instruction sources and task assignees are sent as `source` and `assignee`, respectively. Compaction summaries are available as both `compact_summary` and `summary`.

## Live lifecycle tests

The live suite uses Codex with `gpt-6-luna` by default. Set `HOOKS_LIVE_PROVIDER=openai` to test a valid OpenAI API key. The `copilot` route is selectable for diagnostics. This project uses Copilot for embeddings and expects chat generation through Codex.

Set `HOOKS_LIVE_SWITCH_MODEL` to a different model at or above the project's `gpt-6-luna` minimum, such as `gpt-6-sol` when the account serves it. The allowed-switch scenario preflights that model and reports why it skips if the model is unset or unavailable. Every other event remains required in that run. A run with both models available requires every event in `HOOK_EVENT_NAMES`.

```powershell
$env:HOOKS_LIVE_PROVIDER = 'codex'
$env:HOOKS_LIVE_SWITCH_MODEL = 'gpt-6-sol'
node --env-file=.env node_modules/vitest/vitest.mjs run --config vitest.integration.config.ts tests/integration/hooks-live.spec.ts
```

The suite writes per-scenario results and the event-to-scenario matrix in `coverage.json` under `.temp/hooks-live/<timestamp>/`.
