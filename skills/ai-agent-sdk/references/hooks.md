# Lifecycle hooks

Named lifecycle events with matcher-filtered handlers, modelled on Claude Code
hooks. New in 0.1.19. Hooks compile onto the existing `ToolInterceptor`,
`TurnHooks` and `ApprovalBroker` pipeline. They do not bypass it.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    defineHooks({
      PreToolUse: [{
        matcher: 'delete_file|remove_directory',
        onFailure: 'block',
        handler: () => ({ decision: 'deny', reason: 'This session is read-only.' }),
      }],
    }),
    defineHooks({
      SessionStart: [{ handler: ({ source }) => ({ systemMessage: `Session ${source}` }) }],
    }),
  ],
})

try {
  await session.run('…', {
    onEvent: event => { if (event.type === 'hook-system-message') log(event.hookEventName, event.message) },
  })
} finally {
  await session.close()
}
```

## Where it plugs in

| Surface | Option |
| --- | --- |
| `defineAgent()` session | `createSession({ registry, lifecycleHooks })`, `resumeSession({ snapshot, registry, lifecycleHooks })` |
| `runAgent` | `runAgent({ registry, history, config, lifecycleHooks })`. Each call is a standalone session (`SessionStart` + `SessionEnd`). |
| Managed team | `createManagedAgentTeam({ lifecycleHooks })` applies to lead and workers, plus `leadSessionOptions.lifecycleHooks`, `workerSessionOptions.lifecycleHooks` and `workerSessionOptionsFactory`. Team-wide registrations come first. |

Runtime agents accept `lifecycleHooks` on the definition and in `createSession()`
and `resumeSession(snapshot, options)`. Definition registrations come first.
Runtime team members can pass hooks in their `session` options. Import hook
names and types from `@alvin0/ai-agent-sdk-core/agent`.

Close a standalone runtime session with `await session.close()` to fire
`SessionEnd` once with reason `close` for its started lifecycle. During an
active operation, wait for `whenIdle()` before closing. Use `team.close()` for
member sessions.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Review the request.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Review the latest changes.')
```

Do not confuse it with `hooks: TurnHooks` (`beforeStep`, `onRequestError`,
`checkpoint`, `beforeCompletion`, `onTurnEnd`). That is a separate option, and
both can be set. A `beforeCompletion` that returns a decision suppresses `Stop`
for that candidate.

## Contract

```ts
interface HookRegistration<E> {
  id?: string                 // default `<event>#<index>`; used in logs/accounting
  matcher?: string | RegExp   // see below; ignored on events without a match field
  handler: (input: HookInput<E>) => HookOutput<E> | void | Promise<HookOutput<E> | void>
  timeoutMs?: number          // default DEFAULT_HOOK_TIMEOUT_MS = 60_000
  onFailure?: 'ignore' | 'block'   // default 'ignore'
  async?: boolean             // fire and forget
}
type HooksConfig = { [E in HookEventName]?: readonly HookRegistration<E>[] }
```

Input base: `hookEventName`, `signal` (aborted on run cancel or timeout),
`conversationId?`, `runId?`, `turn?`, `step?`, `agentId?`/`agentType?` (managed
worker). Tool events: `toolName`, `toolCallId`, `parentCallId?`, `args` (parsed).

Common output on every event: `continue?: boolean`, `stopReason?`,
`systemMessage?`. `systemMessage` goes to the app as a `hook-system-message`
run event (`HookMessageEvent`), never to the model. `additionalContext` becomes
one app-sourced user message before the next model request.

## Matchers

- Omitted or `'*'` matches all subjects. A string is exact and case-sensitive.
  `'a|b'` is an exact list. A RegExp uses `new RegExp(m).test(subject)`, which is
  **unanchored**.
- If the subject is missing (non-string), only matcher-less or `'*'` registrations run.
- `HOOK_MATCH_FIELD`: `toolName` (PreToolUse, PermissionRequest,
  PermissionDenied, PostToolUse, PostToolUseFailure), `source` (SessionStart),
  `reason` (SessionEnd), `trigger` (Pre/PostCompact), `agentType`
  (SubagentStart/Stop), `error.code` (StopFailure), `loadReason`
  (InstructionsLoaded), `toModel` (Pre/PostModelSwitch), `notificationType`
  (Notification).
- No subject: UserPromptSubmit, PostToolBatch, Stop, TaskCreated, TaskCompleted.

## Events (`HOOK_EVENT_NAMES`, 21)

| Event | Key input | Event output |
| --- | --- | --- |
| `SessionStart` | `source: 'startup' \| 'resume'` | `additionalContext` |
| `SessionEnd` | `reason: 'close' \| 'reset' \| 'error' \| 'other'` | — |
| `UserPromptSubmit` | `prompt`, `message` | `block` (ends run), `updatedPrompt`, `additionalContext` |
| `PreToolUse` | tool fields, `rawArguments` | `decision: 'allow' \| 'deny' \| 'ask'`, `updatedArgs`, `additionalContext` |
| `PermissionRequest` | tool fields, `reason?` | `decision: 'allow' \| 'deny' \| 'abort'`, `updatedArgs` |
| `PermissionDenied` | tool fields, `reason`, `by: 'hook' \| 'interceptor' \| 'approver'` | `additionalContext` |
| `PostToolUse` | tool fields, `result`, `durationMs?` | `block` (result → tool failure with reason), `updatedResult: ContentBlock[]`, `additionalContext` |
| `PostToolUseFailure` | tool fields, `error`, `result`, `durationMs?` | `additionalContext` |
| `PostToolBatch` | `calls[] { toolName, toolCallId, isError }` | `block` (ends run), `additionalContext` |
| `Stop` | `lastAssistantMessage`, `reason`, `stopHookActive` | `block` + `reason` → continue the turn |
| `StopFailure` | `error`, `reason` | — |
| `PreCompact` | `trigger` | `block` (skip this compaction), `customInstructions` |
| `PostCompact` | `trigger`, `summary?` | `additionalContext` |
| `SubagentStart` | `agentId`, `agentType?`, `task?` | `block` (ends worker run), `additionalContext` |
| `SubagentStop` | `agentId`, `agentType?`, `lastAssistantMessage`, `stopHookActive` | `block` → continue the worker |
| `TaskCreated` | `taskId`, `subject`, `description?`, `assignee?` | `block` (`LIFECYCLE_TASK_BLOCKED`) |
| `TaskCompleted` | `taskId`, `subject`, `assignee?` | `block` (`LIFECYCLE_TASK_BLOCKED`) |
| `InstructionsLoaded` | `source`, `loadReason`, `id?` | — |
| `PreModelSwitch` | `fromModel?`, `toModel`, `fromProvider?`, `toProvider?` | `decision: 'allow' \| 'deny'` (deny → `LIFECYCLE_MODEL_SWITCH_DENIED`) |
| `PostModelSwitch` | same | `additionalContext` |
| `Notification` | `notificationType`, `message` | — |

Tool semantics:

- `PreToolUse` runs after the initial parse and before app interceptors.
  `allow` = no objection. Interceptors and approvals still apply. `ask`
  upgrades an inner `allow` to an approval request.
- `PermissionRequest` fires on `ask`. `allow` skips the broker, `deny` produces
  a denied tool failure, and `abort` withdraws the turn (the run rejects). With
  no decision, the broker is used. With no broker, the call is denied.
- `updatedArgs` replaces the whole args object. It is re-parsed by the tool's
  `parse` and re-checked by later policy. A `PermissionRequest` rewrite is
  re-run through pre-tool policy with rewrites disabled.
- `PostToolUse` runs after the tool executed. Use `updatedResult` for redaction.

## Merge (all matching handlers run concurrently)

- Decisions: PreToolUse `deny > ask > allow`; PermissionRequest
  `abort > deny > allow`; PreModelSwitch `deny > allow`. Any `block` wins
  elsewhere. `reason` comes from the first registration at the winning priority
  (config order, then registration order).
- `additionalContext` is joined in order (`\n\n`). `customInstructions` is
  joined with `\n`.
- Differing `updatedArgs`/`updatedPrompt`/`updatedResult` = failure for every
  writer, and each writer's `onFailure` applies. Identical values are allowed.
- `continue: false` stops the run after the event: the error has code
  `LIFECYCLE_HOOK_STOP` and message `stopReason`, defaulting to
  `<event> hook stopped the run`. A `block` on UserPromptSubmit, PostToolBatch
  or SubagentStart throws the same code.

## Failures, async, Stop cap

- A throw, a timeout or invalid output is a failure. The SDK logs a warning
  and records a `hook` accounting error for synchronous registrations. The error never reaches the model.
  `onFailure: 'block'` maps to `deny` (PreToolUse, PermissionRequest,
  PreModelSwitch) or `block` (other blocking events), and does nothing
  elsewhere. Use it for guards and redaction.
- `timeoutMs` must be a positive integer ≤ 2^31−1. The deadline aborts
  `input.signal` and stops the SDK's wait, but cannot kill uncooperative work.
- `async: true` runs in the background and is never awaited. Only
  `systemMessage` and `additionalContext` are kept, and they are delivered at
  the next model step (or the session's next run). `reset()`/`close()` cancels
  background hooks and discards queued output. It cannot gate execution.
- `Stop`/`SubagentStop` `block` sends `reason` as an app message and emits it as
  `hook-system-message`. At most `DEFAULT_STOP_HOOK_CONTINUATION_LIMIT` (8)
  continuations per run, combined. After that, Stop still fires but `block`
  is ignored. Check `stopHookActive` to object only once.

## Out of process: `@alvin0/ai-agent-sdk-hooks-node` (Node 22.12+)

```ts
import { commandHook, httpHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const lifecycleHooks = [
  loadHooksSettings({ files: ['.claude/settings.json'], projectDir: process.cwd(), onDiagnostic: console.warn }),
  defineHooks({
    PreToolUse: [{ matcher: 'run_command', onFailure: 'block',
      handler: commandHook<'PreToolUse'>({ command: process.execPath, args: ['./guard.mjs'], timeoutMs: 5_000 }) }],
    PostToolUse: [{ async: true, handler: httpHook<'PostToolUse'>({
      url: 'https://audit.example.com/hooks',
      headers: { Authorization: 'Bearer ${TOKEN}' }, allowedEnvVars: ['TOKEN'] }) }],
  }),
]
```

- Pass the event type argument (`commandHook<'PreToolUse'>`) when placing a
  handler in a typed event slot.
- Command: `{ command, args }` runs directly. `{ command, shell: 'bash' |
  'powershell' | true }` runs through a shell (`.cmd`/`.bat` on Windows need
  it). It runs in `projectDir`, inherits the env and gets `HOOK_PROJECT_DIR`.
  The default timeout is 60 s and output is capped at 1 MiB per stream
  (`maxOutputBytes`).
- HTTP: POSTs the JSON and uses `redirect: 'error'`. Headers expand `$VAR`/`${VAR}`
  only for names in `allowedEnvVars`. Non-2xx, a body that is not a single
  object, or a timeout throws `HookHandlerError`.
- Settings: reads only the listed files, resolved from `projectDir`, using the
  Claude Code layout `{ hooks: { Event: [{ matcher, hooks: [{ type: 'command' | 'http', … }] }] } }`.
  `timeout` is in seconds. `async`, `onFailure` (`continue` = `ignore`) and
  `${HOOK_PROJECT_DIR}` expansion are supported. A name-only matcher (`a, b|c`)
  is an exact list. Anything else becomes a RegExp. Duplicates are dropped.
  `disableAllHooks: true` in any file returns `{}`. Unknown events/keys go to
  `onDiagnostic`.
- Wire: one snake_case JSON object (`hook_event_name`, `session_id`, `cwd`,
  `tool_name`, `tool_input`, `tool_use_id`, `tool_response`, …). Tool
  args/results keep their own keys.
  - exit 0 + JSON maps to an output. Use top-level
    `decision`/`reason`/`continue`/`stopReason`/`systemMessage`, or
    `hookSpecificOutput` with a matching `hookEventName`: `permissionDecision`,
    `permissionDecisionReason`, `updatedInput`, `decision.behavior`,
    `updatedToolOutput`, `updatedPrompt`, `customInstructions`,
    `additionalContext`.
  - exit 0 + plain text is `additionalContext` (SessionStart,
    UserPromptSubmit, PostModelSwitch) or `customInstructions` (PreCompact),
    and is ignored elsewhere.
  - exit 2 denies or blocks with stderr as the reason. On non-blocking events,
    stderr becomes a `systemMessage`.
  - Any other exit code, a spawn error or a timeout throws `HookHandlerError`,
    and `onFailure` applies.
- Full per-event wire table: `packages/hooks-node/README.md`.

## Security

Hooks are trusted code. They see unredacted prompts, args and results. Put
authorization in `PreToolUse`/`PermissionRequest` with `onFailure: 'block'`.
Keep approval and redaction hooks synchronous. Review settings files before
loading them: there is no trust dialog.
