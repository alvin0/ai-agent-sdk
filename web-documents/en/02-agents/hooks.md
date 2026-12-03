# Lifecycle Hooks

Lifecycle hooks run your code at named points in an agent's life — a session
starts, the user submits a prompt, a tool is about to run, the model wants to
stop. Each event takes a list of handlers, filtered by a matcher. A handler
can observe the event, add context for the model, rewrite an input, or block
the action.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const readOnly = defineHooks({
  PreToolUse: [{
    matcher: 'delete_file|move_file',
    handler: ({ toolName }) => ({ decision: 'deny', reason: `${toolName} is disabled here.` }),
  }],
})
```

The event names and output fields follow the
[Claude Code hooks reference](https://code.claude.com/docs/en/hooks). Hooks are
new in 0.1.19. They compile down to the existing tool interceptor, turn hook and
approval pipeline, so a hook decision takes the same policy path as one made in
code.

## Hooks, interceptors, approvals, turn hooks

| Mechanism | Use it for | Shape |
| --- | --- | --- |
| `lifecycleHooks` | Policy, auditing and context injection keyed by event name. Can be loaded from a settings file or run out of process. | Many handlers per event. They run concurrently and their outputs are merged. |
| `interceptors` | Ordered middleware around one tool call, including wrapping `execute` itself | A nested chain. Order is guaranteed. |
| `approvals` | A decision a person (or a fixed test broker) must make about an `ask` | One broker per session. |
| `hooks` | Control of the turn loop itself: `beforeStep`, `onRequestError`, `checkpoint`, `beforeCompletion`, `onTurnEnd` | One function per slot. See [Lifecycle](/en/02-agents/lifecycle#turn-hooks). |

`lifecycleHooks` and `hooks` are separate options, and you can use both. When
both are set, your `beforeCompletion` runs first. If it returns a decision,
the `Stop` hooks do not fire for that completion candidate.

Use an interceptor when you need ordering between handlers. No ordering is
guaranteed between lifecycle handlers.

## Quick start: block a dangerous tool

```ts
import { defineAgent, defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = defineAgent({
  id: 'files',
  instructions: 'Help the user manage project files.',
  provider: 'openai',
  model: 'gpt-6-luna',
})

const session = agent.createSession({
  registry,
  tools: [readFile, writeFile, deleteFile],
  lifecycleHooks: defineHooks({
    PreToolUse: [{
      id: 'no-deletes',
      matcher: 'delete_file',
      onFailure: 'block',
      handler: () => ({ decision: 'deny', reason: 'Deleting files is disabled in this workspace.' }),
    }],
  }),
})

try {
  await session.run('Remove the stale build output.')
} finally {
  await session.close()
}
```

A denied call becomes a tool failure. The model reads the `reason` and can try
something else. Its turn continues. `onFailure: 'block'` makes the guard fail
closed. If the handler throws or times out, the call is still denied.

`defineHooks` returns its argument unchanged. It exists to give each handler
the typed `HookInput` and `HookOutput` of its event.

## Configuring `lifecycleHooks`

`lifecycleHooks` accepts one `HooksConfig` or an array of them. Arrays let you
combine a policy module, a settings file and per-session additions without
merging objects by hand.

| Where | Option |
| --- | --- |
| `defineAgent()` session | `agent.createSession({ registry, lifecycleHooks })` and `agent.resumeSession({ snapshot, registry, lifecycleHooks })` |
| Low-level loop | `runAgent({ registry, history, config, lifecycleHooks })` |
| Managed team | `createManagedAgentTeam({ lifecycleHooks })` for the lead and every worker. Add role-specific hooks in `leadSessionOptions.lifecycleHooks` or `workerSessionOptions.lifecycleHooks` (also returned by `workerSessionOptionsFactory`). Team-wide registrations come first. |

Runtime agents accept `lifecycleHooks` on the definition and in `createSession()`
and `resumeSession(snapshot, options)`. Definition registrations come first.
Runtime team members can use their `session` options.

Call `await session.close()` to end a started lifecycle permanently. It fires
`SessionEnd` once with reason `close`. For team members, call `team.close()`.
Use `reset()` when you want the next run to start a new lifecycle. Dropping a
session reference alone does not trigger `SessionEnd`.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Review the request.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Review the latest changes.')
```

```ts
import { createManagedAgentTeam, defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const team = createManagedAgentTeam({
  registry,
  lead,
  lifecycleHooks: [auditHooks, readOnly],              // lead and workers
  workerSessionOptions: {
    lifecycleHooks: defineHooks({
      SubagentStart: [{ handler: ({ agentId, task }) => ({ systemMessage: `${agentId}: ${task ?? ''}` }) }],
    }),
  },
})
```

`runAgent` treats each call as a standalone session. `SessionStart` fires when
the call begins and `SessionEnd` fires when it finishes. Reuse the same
`History` across calls so `PreModelSwitch` can compare models.

Every handler receives `HookInput<Event>`. It carries `hookEventName`, an
`AbortSignal`, and `conversationId`, `runId`, `turn` and `step` when they are
known. Handlers inside a managed worker also get `agentId` and `agentType`. Tool
calls made by a program tool carry `parentCallId`. A handler may return
nothing or a `HookOutput<Event>`, either directly or as a promise.

### Reading `systemMessage`

`systemMessage` goes to your application, never to the model. It arrives as a
`hook-system-message` run event:

```ts
await session.run('Verify the supplied account.', {
  onEvent: event => {
    if (event.type === 'hook-system-message') ui.notice(`[${event.hookEventName}] ${event.message}`)
  },
})
```

The event type is `HookMessageEvent`. It is part of `AgentRunEvent`, so it also
appears when you iterate `runAgent` or a session stream.

## Matchers

A registration's `matcher` is tested against one field of the event input,
called the event's subject:

| `matcher` | Matches |
| --- | --- |
| omitted or `'*'` | Every subject |
| `'write_file'` | Exactly `write_file`. Matching is case-sensitive. |
| `'write_file\|delete_file'` | Any name in the `\|`-separated list, each matched exactly |
| `/^crm_/` | Any subject the RegExp matches. Matching is not anchored, so add `^` and `$` yourself. |

`HOOK_MATCH_FIELD` defines the subject of each event:

| Subject field | Events |
| --- | --- |
| `toolName` | `PreToolUse`, `PermissionRequest`, `PermissionDenied`, `PostToolUse`, `PostToolUseFailure` |
| `source` | `SessionStart` (`startup`, `resume`) |
| `reason` | `SessionEnd` (`close`, `reset`, `error`, `other`) |
| `trigger` | `PreCompact`, `PostCompact` (`pressure`, `context-overflow`, `manual`) |
| `agentType` | `SubagentStart`, `SubagentStop` |
| `error.code` | `StopFailure` |
| `loadReason` | `InstructionsLoaded` (`session-start`, `skill-activated`, `lazy`) |
| `toModel` | `PreModelSwitch`, `PostModelSwitch` |
| `notificationType` | `Notification` (`approval-pending`, `user-input-requested`, `budget-warning`, `other`) |

`UserPromptSubmit`, `PostToolBatch`, `Stop`, `TaskCreated` and `TaskCompleted`
have no subject. Their matcher is ignored and every registration runs. If an
event's subject is missing, for example a `StopFailure` with no error code,
only registrations with no matcher or `'*'` run.

## Events

All 21 names are in `HOOK_EVENT_NAMES`. Every event also accepts the common
outputs `continue`, `stopReason` and `systemMessage`. The last column lists
only the outputs specific to that event.

| Event | Fires when | Subject | What its output can do |
| --- | --- | --- | --- |
| `SessionStart` | First run of a new (`startup`) or resumed (`resume`) session | `source` | `additionalContext` |
| `SessionEnd` | A started session closes, resets or hits a run error | `reason` | — |
| `UserPromptSubmit` | User input is admitted, including input injected while a run is in flight | — | `block` ends the run. `updatedPrompt` replaces the text. `additionalContext` |
| `PreToolUse` | After arguments are parsed, before application interceptors | `toolName` | `deny`, `ask` or `allow`. `updatedArgs`. `additionalContext` |
| `PermissionRequest` | Tool policy asked for approval (`ask`) | `toolName` | `allow` runs the call without the broker. `deny` refuses it. `abort` withdraws the turn. `updatedArgs` |
| `PermissionDenied` | A hook, interceptor or approver denied a call | `toolName` | `additionalContext` |
| `PostToolUse` | A tool returned a successful result | `toolName` | `block` hides the result. `updatedResult` replaces it. `additionalContext` |
| `PostToolUseFailure` | A tool returned an error result | `toolName` | `additionalContext` |
| `PostToolBatch` | One scheduler batch of tool results was committed | — | `block` ends the run. `additionalContext` |
| `Stop` | The model wants to stop on its own (in deep modes, after the self-check) | — | `block` keeps it working, and `reason` becomes its next instruction |
| `StopFailure` | A model error or turn runtime failure ended the turn | `error.code` | — |
| `PreCompact` | A compaction attempt is about to start | `trigger` | `block` skips this attempt. `customInstructions` |
| `PostCompact` | A compaction summary was committed | `trigger` | `additionalContext` |
| `SubagentStart` | A managed worker starts a run, including a run woken by team messages | `agentType` | `block` ends the worker run. `additionalContext` |
| `SubagentStop` | A managed worker reaches a completion candidate or a terminal turn | `agentType` | `block` keeps the worker going |
| `TaskCreated` | A collaboration-board task is about to be created | — | `block` rejects the mutation |
| `TaskCompleted` | A collaboration-board task is about to be completed | — | `block` rejects the mutation |
| `InstructionsLoaded` | Agent instructions, per-run instructions or a newly activated skill are about to reach the model | `loadReason` | — |
| `PreModelSwitch` | A later run uses a different provider or model ID | `toModel` | `deny` fails the run before dispatch (`LIFECYCLE_MODEL_SWITCH_DENIED`). `allow` |
| `PostModelSwitch` | The new model binding was admitted | `toModel` | `additionalContext` |
| `Notification` | An approval is waiting, deep mode asks the user for input, or a budget warning is raised | `notificationType` | — |

Notes on the tool events:

- `PreToolUse` `allow` means "no objection". The call still goes through your
  interceptors and approval policy. To approve a call without the broker,
  return `allow` from `PermissionRequest`. `ask` turns an `allow` from the
  interceptors into an approval request. A `deny` from an interceptor still
  applies.
- `updatedArgs` replaces the whole argument object. The tool's `parse`
  validates it again, and later policy checks see the new value, so a rewrite
  cannot skip validation. A replacement from `PermissionRequest` is checked
  against pre-tool policy again, with replacements turned off for that check.
- `PostToolUse` runs after the tool has executed. Use `updatedResult` to
  redact output before the model or the final tool result sees it. A
  `block` turns the call into a tool failure whose text is your `reason`.

```ts
const redactEmails = defineHooks({
  PostToolUse: [{
    matcher: /^crm_/,
    onFailure: 'block',
    handler: ({ result }) => ({
      updatedResult: result.content.map(block => block.type === 'text'
        ? { ...block, text: block.text.replace(/[\w.+-]+@[\w-]+\.[\w.]+/g, '[email]') }
        : block),
    }),
  }],
})
```

## When several handlers match

All matching handlers start at the same time. Results are merged in
configuration order, then registration order:

| Output | Merge rule |
| --- | --- |
| `PreToolUse` `decision` | `deny` > `ask` > `allow` |
| `PermissionRequest` `decision` | `abort` > `deny` > `allow` |
| `PreModelSwitch` `decision` | `deny` > `allow` |
| `decision: 'block'` (other events) | Any `block` wins |
| `reason` | Taken from the first registration at the winning priority |
| `additionalContext` | All values are concatenated in order and added as one app-sourced message before the next model request |
| `customInstructions` | Concatenated in order |
| `updatedArgs`, `updatedPrompt`, `updatedResult` | Identical values are accepted. Different values are a failure for every handler that wrote one, and each handler's `onFailure` applies. |
| `continue: false` | Ends the run after the current event. The run fails with code `LIFECYCLE_HOOK_STOP` and your `stopReason` as the message. |
| `systemMessage` | Every value is emitted as its own `hook-system-message` event |

A `block` from `UserPromptSubmit`, `PostToolBatch` or `SubagentStart` also ends
the run with `LIFECYCLE_HOOK_STOP`. A `PermissionRequest` `abort` withdraws the
turn, and the run rejects with your reason.

## Timeouts and failures

Each handler has its own deadline. The default is `DEFAULT_HOOK_TIMEOUT_MS`
(60 seconds). Set `timeoutMs` to change it. Cancelling the run or passing the
deadline aborts `input.signal`. Pass that signal to any I/O the handler starts.
The deadline only stops the SDK from waiting. Work that ignores the signal
keeps running.

HTTP hook response bodies default to a 1 MiB cap (`maxOutputBytes`).

A throw, a timeout or an invalid output is a handler failure. The failure is
logged and recorded as a `hook` operation error. Error details are not sent to
the model. `onFailure` decides what happens next:

| `onFailure` | Effect |
| --- | --- |
| `'ignore'` (default) | Continue as if the handler returned nothing |
| `'block'` | Use the event's blocking decision: `deny` for `PreToolUse`, `PermissionRequest` and `PreModelSwitch`, `block` for the other blocking events. No effect on events that cannot block. |

Use `'block'` for guards and redaction, where a broken handler must not let the
action through.

Handlers receive a structured-clone copy of the event data, which does not preserve
custom prototypes or functions, and input that cannot be copied blocks any event
that supports a decision.

## Async handlers

```ts
PostToolUse: [{ async: true, handler: input => audit.write(input) }]
```

An `async: true` registration runs in the background, and the event does not
wait for it. Its decisions and rewrites are ignored. Only `systemMessage` and
`additionalContext` are used, and they are delivered at the next model step
after the handler finishes. Output that is still pending when a run ends can be
picked up by the session's next run. `reset()` and `close()` cancel background
handlers and discard their queued output.

Keep approval and redaction hooks synchronous. Only a synchronous handler can
affect the current call.

## The Stop continuation cap

A `Stop` (or `SubagentStop`) `block` sends `reason` to the model as an
app-sourced message and keeps the turn going while budget remains. The reason
is also emitted as a `hook-system-message`. `input.stopHookActive` is `true`
once a hook has already forced a continuation in this run.

```ts
const requireTests = defineHooks({
  Stop: [{
    handler: ({ lastAssistantMessage, stopHookActive }) => {
      if (stopHookActive || lastAssistantMessage.includes('Tests passed')) return
      return { decision: 'block', reason: 'Run the test suite and report the result before finishing.' }
    },
  }],
})
```

A run allows at most `DEFAULT_STOP_HOOK_CONTINUATION_LIMIT` (8) continuations
from `Stop` and `SubagentStop` combined. After that, `Stop` still fires but a
`block` is ignored. Use `stopHookActive` to object only once.

## Out-of-process handlers

`@alvin0/ai-agent-sdk-hooks-node` (Node 22.12+) wraps shell commands and HTTP
endpoints as handlers. It uses the Claude Code wire protocol, so existing
Claude Code hook scripts work unchanged.

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-hooks-node
```

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'
import { commandHook, httpHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    loadHooksSettings({
      files: ['.claude/settings.json'],
      projectDir: process.cwd(),
      onDiagnostic: diagnostic => console.warn(diagnostic),
    }),
    defineHooks({
      PreToolUse: [{
        matcher: 'run_command',
        onFailure: 'block',
        handler: commandHook<'PreToolUse'>({ command: process.execPath, args: ['./hooks/guard.mjs'], timeoutMs: 5_000 }),
      }],
      PostToolUse: [{
        async: true,
        handler: httpHook<'PostToolUse'>({
          url: 'https://audit.example.com/hooks',
          headers: { Authorization: 'Bearer ${AUDIT_TOKEN}' },
          allowedEnvVars: ['AUDIT_TOKEN'],
        }),
      }],
    }),
  ],
})
```

- `commandHook({ command, args })` runs the program directly. Use
  `{ command, shell }` to run a command string through a shell: `shell` can
  be `'bash'`, `'powershell'` or `true` for the platform shell. On Windows,
  `.cmd` and `.bat` files need the shell form. The child runs in the project
  directory, inherits the host environment and gets `HOOK_PROJECT_DIR`.
- `httpHook({ url })` POSTs the same JSON and rejects redirects. Header values
  expand `$VAR` and `${VAR}` only for names listed in `allowedEnvVars`.
- `loadHooksSettings({ files })` reads only the files you pass, resolved from
  `projectDir`. There is no trust dialog, so review every command and URL in
  those files before you load them.

A settings file uses the Claude Code layout. `timeout` is in seconds:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "run_command|write_file",
        "hooks": [
          {
            "type": "command",
            "command": "node",
            "args": ["${HOOK_PROJECT_DIR}/hooks/guard.mjs"],
            "timeout": 5,
            "onFailure": "block"
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "http",
            "url": "https://audit.example.com/hooks",
            "headers": { "Authorization": "Bearer ${AUDIT_TOKEN}" },
            "allowedEnvVars": ["AUDIT_TOKEN"],
            "async": true
          }
        ]
      }
    ]
  }
}
```

In a settings file, a matcher made only of names, spaces, `,` and `|` is a list
of exact names. Anything else is compiled as a RegExp. Shell commands default to
Bash. Duplicate registrations across files are dropped. `"disableAllHooks": true`
in any file turns off the whole merged config. Unknown events, malformed
entries and unknown output keys are reported through `onDiagnostic`.

### Wire protocol

Each handler gets one JSON object: on stdin for a command, or as the request
body for HTTP. Field names are snake_case: `hook_event_name`, `session_id`,
`cwd`, `tool_name`, `tool_input`, `tool_use_id`, `tool_response`, and so on.
Tool arguments and results keep their original keys.

| Command result | Meaning |
| --- | --- |
| Exit 0 with one JSON object | Mapped to a hook output. Use top-level `decision`/`reason`/`continue`/`systemMessage` or `hookSpecificOutput` (`permissionDecision`, `updatedInput`, `updatedToolOutput`, `additionalContext` and others). |
| Exit 0 with plain text | Becomes `additionalContext` for `SessionStart`, `UserPromptSubmit` and `PostModelSwitch`, or `customInstructions` for `PreCompact`. Ignored elsewhere. |
| Exit 2 | Denies or blocks, with stderr as the reason. On events that cannot block, non-empty stderr becomes a `systemMessage`. |
| Any other exit, spawn error or timeout | Throws `HookHandlerError`, so the registration's `onFailure` applies |

An HTTP hook may return an empty body or one JSON object. Error statuses,
redirects and invalid bodies are handler failures.

```js
// hooks/guard.mjs
import { readFileSync } from 'node:fs'

const input = JSON.parse(readFileSync(0, 'utf8'))
if (/\brm\s+-rf\b/.test(String(input.tool_input?.command ?? ''))) {
  console.error('Recursive deletes are not allowed.')
  process.exit(2)
}
```

The [hooks-node README](https://github.com/alvin0/ai-agent-sdk/blob/main/packages/hooks-node/README.md)
has the per-event input and response table for all 21 events.

## Security

Hooks are trusted application code. They see unredacted prompts, parsed tool
arguments and tool results. Command hooks inherit the host environment,
including any credentials in it.

- Put authorization on `PreToolUse` or `PermissionRequest`, with
  `onFailure: 'block'`. A `PermissionRequest` `allow` answers the approval
  request, so control who can register those handlers.
- `PostToolUse` redaction happens after the tool ran. History that already
  existed and your own tool logs can still hold the original data.
- `UserPromptSubmit` `updatedPrompt` changes what the model sees. For input
  already in history, the stored message is replaced in the model-visible
  view.

## Exports

From `@alvin0/ai-agent-sdk-core/agent`: `defineHooks`, `HOOK_EVENT_NAMES`,
`HOOK_MATCH_FIELD`, `DEFAULT_HOOK_TIMEOUT_MS`,
`DEFAULT_STOP_HOOK_CONTINUATION_LIMIT`, and the types `HooksConfig`,
`LifecycleHooksConfig`, `HookRegistration`, `HookHandler`, `HookInput`,
`HookOutput`, `HookEventName`, `HookEventInputMap`, `HookEventOutputMap`,
`HookBaseInput`, `HookCommonOutput`, `HookErrorInfo`, `HookFailurePolicy`,
`HookMessageEvent`.

From `@alvin0/ai-agent-sdk-hooks-node`: `commandHook`, `httpHook`,
`loadHooksSettings`, `HookHandlerError`, and the types `CommandHookOptions`,
`HttpHookOptions`, `LoadHooksSettingsOptions`, `HookDiagnostic`.

## Read next

- [Lifecycle](/en/02-agents/lifecycle) — turn hooks and session lifetime
- [Permissions](/en/03-tools/permissions) — interceptors and the approval broker
- [Core API](/en/13-api-reference/core) — the `/agent` entrypoint
