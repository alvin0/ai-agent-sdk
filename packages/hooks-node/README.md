# @alvin0/ai-agent-sdk-hooks-node

Runtime: **Node 22.12+**.

```sh
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-hooks-node
```

`@alvin0/ai-agent-sdk-hooks-node` adapts Claude Code command and HTTP hooks to the SDK's `lifecycleHooks` session option. It requires Node.js 22.12 or later and `@alvin0/ai-agent-sdk-core`.

```ts
import { commandHook, httpHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const lifecycleHooks = loadHooksSettings({
  files: ['./.claude/settings.json'],
  projectDir: process.cwd(),
  onDiagnostic: diagnostic => console.warn(diagnostic),
})

const guard = commandHook({
  command: process.execPath,
  args: ['./guard.mjs'],
  timeoutMs: 5_000,
})

const audit = httpHook({
  url: 'https://example.com/hooks',
  headers: { Authorization: 'Bearer ${HOOK_TOKEN}' },
  allowedEnvVars: ['HOOK_TOKEN'],
  maxOutputBytes: 64 * 1024,
})
```

Pass `lifecycleHooks` to `AgentSession` or `runAgent`. Register programmatic handlers under the corresponding event in the same config. Each handler receives one JSON object with snake_case event fields and the project directory in `cwd`. The caller's tool arguments and result payloads retain their original keys.

## Wire protocol

Every payload contains `hook_event_name` and `cwd`. Common fields appear when
available: `session_id`, `run_id`, `turn`, `step`, `agent_id`, and `agent_type`.
Tool events share `tool_name`, `tool_input`, `tool_use_id`, and optional
`parent_tool_use_id` (called **tool fields** below). Nested tool arguments,
results, messages, and error objects retain their SDK structure.

All events accept the top-level JSON fields `continue`, `stopReason`, and
`systemMessage`. The legacy `suppressOutput` field has no effect. In the table, **block** means top-level
`{ "decision": "block", "reason": "…" }`. The other named response fields
go in `hookSpecificOutput` alongside the matching `hookEventName`. A question
mark denotes an optional payload field.

| Event | Event-specific input fields | Event-specific JSON response |
| --- | --- | --- |
| `SessionStart` | `source` | `additionalContext` |
| `SessionEnd` | `reason` | Common fields only |
| `UserPromptSubmit` | `prompt`, `message` (structured user message) | Block, `updatedPrompt`, `additionalContext` |
| `PreToolUse` | Tool fields, `raw_arguments` | `permissionDecision` (`allow`, `deny`, `ask`), `permissionDecisionReason`, `updatedInput`, `additionalContext` |
| `PermissionRequest` | Tool fields, `reason?` | `decision.behavior` (`allow`, `deny`, `abort`), `decision.message`, `decision.updatedInput` on allow |
| `PermissionDenied` | Tool fields, `reason`, `by` | `additionalContext` |
| `PostToolUse` | Tool fields, `tool_response`, `duration_ms?` | Block, `updatedToolOutput`, `additionalContext` |
| `PostToolUseFailure` | Tool fields, `tool_response`, `error`, `duration_ms?` | `additionalContext` |
| `PostToolBatch` | `tool_calls` (ordered entries with `tool_name`, `tool_use_id`, `is_error`) | Block, `additionalContext` |
| `Stop` | `last_assistant_message`, `stop_hook_active`, `reason` (turn end object) | Block |
| `StopFailure` | `error` (message and optional code), `reason` (turn end object) | Common fields only |
| `PreCompact` | `trigger`, `custom_instructions` (null) | Block, `customInstructions` |
| `PostCompact` | `trigger`, `compact_summary?`, `summary?` (same value) | `additionalContext` |
| `SubagentStart` | `agent_id`, `agent_type?`, `task?` | Block, `additionalContext` |
| `SubagentStop` | `agent_id`, `agent_type?`, `last_assistant_message`, `stop_hook_active` | Block |
| `TaskCreated` | `task_id`, `task_subject`, `task_description?`, `assignee?` | Block |
| `TaskCompleted` | `task_id`, `task_subject`, `assignee?` | Block |
| `InstructionsLoaded` | `source` (SDK instruction ID or origin), `load_reason`, `id?` (skill ID) | Common fields only |
| `PreModelSwitch` | `from_model?`, `to_model`, `from_provider?`, `to_provider?` | `permissionDecision` (`allow`, `deny`; `ask` maps to deny), `permissionDecisionReason` |
| `PostModelSwitch` | `from_model?`, `to_model`, `from_provider?`, `to_provider?` | `additionalContext` |
| `Notification` | `notification_type`, `message` | Common fields only |

Top-level `decision: "block"` also denies `PreToolUse`, `PermissionRequest`,
and `PreModelSwitch`. These three accept top-level `allow` and `deny`;
`PreToolUse` also accepts `ask` and the legacy `approve` (allow),
and `PermissionRequest` accepts `abort`. `updatedInput` maps to the core
`updatedArgs` field. `updatedToolOutput` maps to `updatedResult` as text
blocks, with other JSON values serialized to text.
When `PreToolUse` supplies both decision forms, `deny` takes precedence over
`ask`, and `ask` takes precedence over `allow`.

## Command hooks

Use `{ command, args }` for direct execution and `{ command, shell }` for a shell command string. Use `shell: 'bash'` for Bash, `shell: 'powershell'` for PowerShell, or `shell: true` for the platform shell. On Windows, use shell form for `.cmd` and `.bat` files. Commands inherit the host process environment, including any credentials in it. The working directory is the project directory, which the SDK also sets as `HOOK_PROJECT_DIR`. Command input and output use UTF-8.

Exit 0 accepts a single JSON object. Plain stdout becomes context for `SessionStart`, `UserPromptSubmit`, and `PostModelSwitch`, or compaction instructions for `PreCompact`. Exit 2 uses captured stderr as the reason and maps to the event's denial or blocking decision, when available. On other events, it emits nonempty stderr as a system message. The default timeout is 60 seconds and the default capture cap is 1 MiB per stream. The SDK drains excess output until exit or the deadline. It rejects overflow for commands that finish with any code other than 2. Spawn errors, other exit codes, and timeouts raise `HookHandlerError` for the registration's `onFailure` policy. Abort and timeout terminate the process group on POSIX and use `taskkill /T /F` on Windows. Keep the Windows parent process running until its descendants exit so Windows can identify the tree.

## HTTP hooks

HTTP hooks POST the same JSON. A successful response can be empty or contain a single JSON object. The response body is capped at 1 MiB by default. Set `maxOutputBytes` to a positive safe integer to change the cap. If the declared `Content-Length` or the bytes read from the body exceed the cap, the SDK cancels the body and raises `HookHandlerError`. Header values expand `$VAR` and `${VAR}` only for names listed in `allowedEnvVars`. Disallowed and unset variables expand to empty strings. An allowed `HOOK_PROJECT_DIR` uses the resolved project directory. Redirects, HTTP errors, invalid bodies, connection failures, and timeouts raise `HookHandlerError`.

Settings headers can use the exact `${HOOK_PROJECT_DIR}` placeholder without an
allowlist entry. The bare `$HOOK_PROJECT_DIR` form still requires an explicit entry.

## Settings files

The loader only reads the files explicitly passed to it. Relative paths resolve from `projectDir`. Explicit paths can point to files outside the project. SDK runs have no interactive trust dialog, so review the commands and endpoints in each file before loading it. The loader supports `${HOOK_PROJECT_DIR}` in file paths, commands, arguments, URLs, and headers. Settings command hooks with an `args` array run directly. Shell commands default to Bash. Configure `shell` explicitly for PowerShell or the Windows platform shell. Double-quote paths containing `${HOOK_PROJECT_DIR}` in shell commands so the shell treats a path with spaces as one argument.

Use `*` or an empty matcher for all subjects. Comma- and pipe-separated names are exact matches. Other patterns containing regex punctuation compile as regular expressions. Timeout values are in seconds. `async` and `onFailure` carry through to core hook registrations. Deduplication compares the event, matcher, lifecycle options, and transport configuration. Setting `disableAllHooks: true` in any supplied file disables the merged config. Unknown events, malformed registrations, and unknown JSON output keys are reported through `onDiagnostic`. A mismatched `hookSpecificOutput.hookEventName` fails the handler. An unreadable file or invalid top-level JSON throws.

See the [Claude Code hooks reference](https://code.claude.com/docs/en/hooks) and [hooks guide](https://code.claude.com/docs/en/hooks-guide) for the upstream protocol.
