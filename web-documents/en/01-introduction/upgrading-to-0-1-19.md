# Upgrading to 0.1.19

Upgrade the SDK packages together to **0.1.19**. The workspace has 32 package
manifests, of which 31 are publishable; `testkit` remains private. Three
packages are new in this release: `@alvin0/ai-agent-sdk-hooks-node`,
`@alvin0/ai-agent-sdk-code-mode` and `@alvin0/ai-agent-sdk-code-mode-quickjs`.
A push to `main` triggers guarded publication, while manual Release dispatch
defaults to a dry run.

The 0.1.19 section of the repository `CHANGELOG.md` is
authoritative. This guide covers what a host must check. Every new feature in
this release is opt-in: an application that sets none of the new options keeps
its 0.1.18 behaviour.

## Breaking changes for program grants

These changes only affect applications that use experimental code mode
(`experimentalCodeMode`) or the lower-level program grants
(`experimentalPrograms`):

- A forced `toolChoice` that names a child tool hidden behind a program grant
  now raises `TypeError` before any model request. Force the visible program
  tool instead. Managed leads may force a visible program tool.
- An active explicit grant that names a native (provider-executed) tool now
  raises `TypeError`. Native tools always stay model-facing; remove them from
  the grant.

## New: lifecycle hooks

Pass `lifecycleHooks` to a `defineAgent()` session (`agent.createSession`),
`runAgent` or a managed team to observe or steer 21 lifecycle events, from `SessionStart` to `PostToolUse`,
`Stop` and `PreCompact`. Hooks run on the existing interceptor, turn-hook and
approval pipeline, so a hook decision goes through the same policy path as a
direct call.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const session = agent.createSession({
  registry,
  lifecycleHooks: defineHooks({
    PreToolUse: [{
      matcher: 'delete_file|remove_directory',
      onFailure: 'block',
      handler: () => ({ decision: 'deny', reason: 'This session is read-only.' }),
    }],
  }),
})
```

`lifecycleHooks` is separate from the existing session `hooks` option
(`beforeCompletion`, `onTurnEnd` and the other turn hooks), which is unchanged.
A handler that throws or times out (60 s by default) is ignored unless its
registration sets `onFailure: 'block'`. `systemMessage` outputs reach the
application as `hook-system-message` run events and never reach the model. Runtime
agents accept `lifecycleHooks` on `runtime.agent(...)`, `createSession(...)`,
and `resumeSession(snapshot, ...)`. Definition registrations come first.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Review the request.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Review the latest changes.')
```

See [Lifecycle Hooks](/en/02-agents/hooks) for every event, matcher and merge rule.

Runtime sessions returned by `createSession()` or `resumeSession()` now expose
`close()`. It fires `SessionEnd` once with reason `close` for a started lifecycle.
If work is active, wait for `session.whenIdle()` before closing. Use `team.close()`
for team members. One-shot `agent.generate()` and `agent.stream()` still close
their implicit sessions automatically.

## New: out-of-process hooks

`@alvin0/ai-agent-sdk-hooks-node` runs hook handlers as commands or HTTP
endpoints with the Claude Code hook wire protocol, and loads the `hooks` block
of Claude Code style settings files.

```ts
import { commandHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    loadHooksSettings({ files: ['.claude/settings.json'] }),
    { PreToolUse: [{ matcher: 'shell', handler: commandHook<'PreToolUse'>({ command: 'node', args: ['scripts/guard.mjs'] }) }] },
  ],
})
```

A command that exits with code 2 blocks the action with its stderr as the
reason; any other non-zero exit is a handler failure. See the
[package README](https://github.com/alvin0/ai-agent-sdk/blob/main/packages/hooks-node/README.md) for the full protocol.

## New: experimental code mode

Code mode lets the model write one short program that calls granted tools as
`tools.name(args)` instead of making one tool call per model round. It is
experimental and off by default: supply an executor once in the runtime
configuration, then opt in per agent or session with `experimentalCodeMode`.

```ts
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers, experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})
const agent = runtime.agent({
  id: 'analyst', model, instructions, tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'] },
})
```

Child calls still pass the same policy, approval and interceptor stages as
direct calls, and approval or user-input waits do not count against program
deadlines. See [Code Mode](/en/12-experimental/code-mode).

## Windows fixes in the Node observation journals

No action is needed. The Node journals now write segments with explicit offsets,
so a failed write can be rolled back on Windows, and replacing a journal cursor
retries briefly when antivirus or the search indexer holds the file open instead
of failing with `EPERM`.

## Checking the upgrade

1. Install every `@alvin0/ai-agent-sdk-*` package at `0.1.19`; mixing versions
   is not supported.
2. Confirm `SDK_VERSION` from `@alvin0/ai-agent-sdk-core` reports `0.1.19`.
3. If you use program grants, search for forced `toolChoice` values and grants
   that name native tools (see above).
4. Run your test suite. Local checks do not prove npm publication or hosted CI
   success.

## See also

- [Lifecycle Hooks](/en/02-agents/hooks)
- [Code Mode](/en/12-experimental/code-mode)
- [Agent lifecycle](/en/02-agents/lifecycle)
- [Observability](/en/10-advanced/observability)
- [Upgrading to 0.1.14](/en/01-introduction/upgrading-to-0-1-14)
