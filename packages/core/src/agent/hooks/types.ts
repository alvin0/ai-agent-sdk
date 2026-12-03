/**
 * Lifecycle hooks: a registry of named events, each with matcher-filtered handlers.
 *
 * Modelled on Claude Code's hooks (https://code.claude.com/docs/en/hooks), adapted
 * to an in-process TypeScript SDK:
 *
 * - Handlers are functions. Out-of-process handlers (shell commands, HTTP
 *   endpoints, settings files) live in `@alvin0/ai-agent-sdk-hooks-node` and adapt
 *   to {@link HookHandler}.
 * - All handlers matching one event run concurrently. Their outputs are merged
 *   with the most restrictive decision winning (`deny` > `ask` > `allow`,
 *   `block` over nothing). No ordering between handlers is promised; code that
 *   needs ordering uses `ToolInterceptor`, which stays a nested middleware chain.
 * - The registry compiles down to the existing extension points
 *   (`ToolInterceptor`, `TurnHooks`, `ApprovalBroker`) instead of running beside them.
 *
 * Events with no SDK counterpart are intentionally absent: Setup, CwdChanged,
 * FileChanged, ConfigChange, DirectoryAdded, WorktreeCreate/Remove, MessageDisplay,
 * TeammateIdle, Elicitation/ElicitationResult, UserPromptExpansion,
 * PreSkillShellCommand. They describe the Claude Code CLI, not an agent runtime.
 *
 * @module ai-agent-sdk/agent/hooks
 */

import type { ContentBlock } from '../../message/content.ts'
import type { UserMessage } from '../../message/message.ts'
import type { ToolCallId } from '../../primitives/brand.ts'
import type { ToolExecutionResult } from '../tool/definition.ts'
import type { CompactionTrigger, TurnEndReason } from '../loop/events.ts'

/** Every event a {@link HooksConfig} can register for. */
export const HOOK_EVENT_NAMES = Object.freeze([
  'SessionStart',
  'SessionEnd',
  'UserPromptSubmit',
  'PreToolUse',
  'PermissionRequest',
  'PermissionDenied',
  'PostToolUse',
  'PostToolUseFailure',
  'PostToolBatch',
  'Stop',
  'StopFailure',
  'PreCompact',
  'PostCompact',
  'SubagentStart',
  'SubagentStop',
  'TaskCreated',
  'TaskCompleted',
  'InstructionsLoaded',
  'PreModelSwitch',
  'PostModelSwitch',
  'Notification',
] as const)

export type HookEventName = typeof HOOK_EVENT_NAMES[number]

/** A plain error description; hooks never receive live Error objects. */
export interface HookErrorInfo {
  readonly message: string
  readonly code?: string
}

/** Fields present on every hook input. */
export interface HookBaseInput<E extends HookEventName = HookEventName> {
  readonly hookEventName: E
  /** The session's conversation id, when the event belongs to a session. */
  readonly conversationId?: string
  /** The run (one `run`/`stream` call) the event belongs to, when any. */
  readonly runId?: string
  readonly turn?: number
  readonly step?: number
  /** Set when the event fires inside a managed-team worker or delegated agent. */
  readonly agentId?: string
  readonly agentType?: string
  /** Aborted when the run is cancelled or the hook's own timeout passes. */
  readonly signal: AbortSignal
}

interface ToolIdentity {
  readonly toolName: string
  readonly toolCallId: ToolCallId
  /** Set when a program tool made this call: the outer call's id. */
  readonly parentCallId?: ToolCallId
  /** Parsed, validated arguments. */
  readonly args: unknown
}

/** Per-event input payloads (without the base fields). */
export interface HookEventInputMap {
  SessionStart: { readonly source: 'startup' | 'resume' }
  SessionEnd: { readonly reason: 'close' | 'reset' | 'error' | 'other' }
  UserPromptSubmit: {
    /** Concatenated text of the submitted input. */
    readonly prompt: string
    readonly message: UserMessage
  }
  PreToolUse: ToolIdentity & { readonly rawArguments: string }
  PermissionRequest: ToolIdentity & { readonly reason?: string }
  PermissionDenied: ToolIdentity & { readonly reason: string; readonly by: 'hook' | 'interceptor' | 'approver' }
  PostToolUse: ToolIdentity & { readonly result: ToolExecutionResult; readonly durationMs?: number }
  PostToolUseFailure: ToolIdentity & {
    readonly error: HookErrorInfo
    readonly result: ToolExecutionResult
    readonly durationMs?: number
  }
  PostToolBatch: {
    readonly calls: readonly {
      readonly toolName: string
      readonly toolCallId: ToolCallId
      readonly isError: boolean
    }[]
  }
  Stop: {
    readonly lastAssistantMessage: string
    readonly reason: TurnEndReason
    /** True when an earlier Stop hook in this run already forced a continuation. */
    readonly stopHookActive: boolean
  }
  StopFailure: { readonly error: HookErrorInfo; readonly reason: TurnEndReason }
  PreCompact: { readonly trigger: CompactionTrigger }
  PostCompact: { readonly trigger: CompactionTrigger; readonly summary?: string }
  SubagentStart: { readonly agentId: string; readonly agentType?: string; readonly task?: string }
  SubagentStop: {
    readonly agentId: string
    readonly agentType?: string
    readonly lastAssistantMessage: string
    readonly stopHookActive: boolean
  }
  TaskCreated: {
    readonly taskId: string
    readonly subject: string
    readonly description?: string
    readonly assignee?: string
  }
  TaskCompleted: { readonly taskId: string; readonly subject: string; readonly assignee?: string }
  InstructionsLoaded: {
    readonly source: string
    readonly loadReason: 'session-start' | 'skill-activated' | 'lazy'
    readonly id?: string
  }
  PreModelSwitch: ModelSwitchInput
  PostModelSwitch: ModelSwitchInput
  Notification: {
    readonly notificationType: 'approval-pending' | 'user-input-requested' | 'budget-warning' | 'other'
    readonly message: string
  }
}

interface ModelSwitchInput {
  readonly fromModel?: string
  readonly toModel: string
  readonly fromProvider?: string
  readonly toProvider?: string
}

export type HookInput<E extends HookEventName = HookEventName> =
  HookBaseInput<E> & HookEventInputMap[E]

/** Output fields any handler may return. */
export interface HookCommonOutput {
  /** `false` ends the run after the current event, with {@link stopReason}. */
  readonly continue?: boolean
  readonly stopReason?: string
  /** Shown to the application (as a run event), never to the model. */
  readonly systemMessage?: string
}

interface ContextOutput {
  /** Text added to the model's context, as an app-sourced message. */
  readonly additionalContext?: string
}

interface BlockOutput {
  readonly decision?: 'block'
  readonly reason?: string
}

/** Per-event outputs. Fields an event does not list are ignored for it. */
export interface HookEventOutputMap {
  SessionStart: ContextOutput
  SessionEnd: object
  UserPromptSubmit: BlockOutput & ContextOutput & {
    /** Replaces the submitted text before the model sees it. */
    readonly updatedPrompt?: string
  }
  PreToolUse: ContextOutput & {
    readonly decision?: 'allow' | 'deny' | 'ask'
    readonly reason?: string
    /**
     * Replaces the whole argument object. It is re-validated with the tool's
     * `parse` and re-checked by later policy; it is never a validation bypass.
     */
    readonly updatedArgs?: unknown
  }
  PermissionRequest: {
    readonly decision?: 'allow' | 'deny' | 'abort'
    readonly reason?: string
    readonly updatedArgs?: unknown
  }
  PermissionDenied: ContextOutput
  PostToolUse: BlockOutput & ContextOutput & {
    /** Replaces what the model sees. The tool has already run. */
    readonly updatedResult?: readonly ContentBlock[]
  }
  PostToolUseFailure: ContextOutput
  PostToolBatch: BlockOutput & ContextOutput
  /** `block` keeps the agent working; `reason` is given to the model. */
  Stop: BlockOutput
  StopFailure: object
  PreCompact: BlockOutput & { readonly customInstructions?: string }
  PostCompact: ContextOutput
  SubagentStart: BlockOutput & ContextOutput
  SubagentStop: BlockOutput
  TaskCreated: BlockOutput
  TaskCompleted: BlockOutput
  InstructionsLoaded: object
  PreModelSwitch: { readonly decision?: 'allow' | 'deny'; readonly reason?: string }
  PostModelSwitch: ContextOutput
  Notification: object
}

export type HookOutput<E extends HookEventName = HookEventName> =
  HookCommonOutput & HookEventOutputMap[E]

export type HookHandler<E extends HookEventName = HookEventName> = (
  input: HookInput<E>,
) => HookOutput<E> | void | Promise<HookOutput<E> | void>

/**
 * What a handler failure (throw, timeout, invalid output) does.
 * - `ignore` (default): log, report a `hook` operation error for synchronous registrations,
 *   and proceed as if the handler returned nothing.
 * - `block`: treat the failure as the event's blocking decision (`deny` for tool
 *   and permission events, `block` elsewhere). No effect on events that cannot block.
 */
export type HookFailurePolicy = 'ignore' | 'block'

export interface HookRegistration<E extends HookEventName = HookEventName> {
  /** Label used in errors, logs and accounting. Defaults to `<event>#<index>`. */
  readonly id?: string
  /**
   * Filters on the event's subject (see {@link HOOK_MATCH_FIELD}). A string is an
   * exact name or a `|`-separated list of exact names; `'*'` or omitted matches all.
   * Use a RegExp for patterns. Ignored on events without a match field.
   */
  readonly matcher?: string | RegExp
  readonly handler: HookHandler<E>
  /** Per-handler deadline. Defaults to {@link DEFAULT_HOOK_TIMEOUT_MS}. */
  readonly timeoutMs?: number
  readonly onFailure?: HookFailurePolicy
  /**
   * Fire and forget: the event does not wait, and the output is ignored except
   * `systemMessage` and `additionalContext`, which are delivered on the next step.
   */
  readonly async?: boolean
}

export type HooksConfig = {
  readonly [E in HookEventName]?: readonly HookRegistration<E>[]
}

/** The input field each event's matcher is tested against. */
export const HOOK_MATCH_FIELD = Object.freeze({
  PreToolUse: 'toolName',
  PermissionRequest: 'toolName',
  PermissionDenied: 'toolName',
  PostToolUse: 'toolName',
  PostToolUseFailure: 'toolName',
  SessionStart: 'source',
  SessionEnd: 'reason',
  PreCompact: 'trigger',
  PostCompact: 'trigger',
  SubagentStart: 'agentType',
  SubagentStop: 'agentType',
  StopFailure: 'error.code',
  InstructionsLoaded: 'loadReason',
  PreModelSwitch: 'toModel',
  PostModelSwitch: 'toModel',
  Notification: 'notificationType',
} as const satisfies Partial<Record<HookEventName, string>>)

export const DEFAULT_HOOK_TIMEOUT_MS = 60_000

/** Upper bound on consecutive Stop/SubagentStop continuations in one run. */
export const DEFAULT_STOP_HOOK_CONTINUATION_LIMIT = 8

/** Identity helper with full typing for a hooks object. */
export function defineHooks<const T extends HooksConfig>(config: T): T {
  return config
}
