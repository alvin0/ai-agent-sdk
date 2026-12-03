import type { HookEventName, HookInput, HookOutput } from '@alvin0/ai-agent-sdk-core/agent'

export class HookHandlerError extends Error {
  override readonly name = 'HookHandlerError'
}

export interface HookDiagnostic {
  readonly message: string
  readonly event?: string
  readonly file?: string
  readonly key?: string
}

export interface HookTransportOptions {
  readonly projectDir?: string
  readonly timeoutMs?: number
  readonly onDiagnostic?: (diagnostic: HookDiagnostic) => void
}

type JsonObject = Record<string, unknown>

export function isObject(value: unknown): value is JsonObject {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function parseObject(text: string): JsonObject | undefined {
  try {
    const value: unknown = JSON.parse(text.replace(/^\uFEFF/, ''))
    return isObject(value) ? value : undefined
  } catch {
    return undefined
  }
}

const wireNames: Readonly<Record<string, string>> = {
  conversationId: 'session_id',
  args: 'tool_input',
  toolCallId: 'tool_use_id',
  parentCallId: 'parent_tool_use_id',
  result: 'tool_response',
  subject: 'task_subject',
  description: 'task_description',
  calls: 'tool_calls',
}

function wireFields(fields: JsonObject): JsonObject {
  return Object.fromEntries(Object.entries(fields).map(([key, value]) => [
    wireNames[key] ?? key.replace(/[A-Z]/g, letter => '_' + letter.toLowerCase()),
    value,
  ]))
}

export function wireJson(input: HookInput, cwd: string): string {
  const { signal: _signal, ...fields } = input
  const wire = wireFields(fields)
  if ('calls' in fields) wire.tool_calls = fields.calls.map(call => wireFields(call))
  if ('summary' in fields) wire.compact_summary = fields.summary
  if (input.hookEventName === 'PreCompact') wire.custom_instructions = null
  return JSON.stringify({ ...wire, cwd })
}

const plainContextEvents: ReadonlySet<HookEventName> = new Set(['SessionStart', 'UserPromptSubmit', 'PostModelSwitch'])
const contextEvents: ReadonlySet<HookEventName> = new Set([
  ...plainContextEvents, 'PreToolUse', 'PermissionDenied', 'PostToolUse',
  'PostToolUseFailure', 'PostToolBatch', 'PostCompact', 'SubagentStart',
])

export function plainOutput<E extends HookEventName>(event: E, text: string): HookOutput<E> | undefined {
  const context = text.replace(/^\uFEFF/, '').trimEnd()
  if (!context.trim()) return undefined
  if (event === 'PreCompact') return { customInstructions: context } as HookOutput<E>
  if (plainContextEvents.has(event)) return { additionalContext: context } as HookOutput<E>
  return undefined
}

const denyEvents: ReadonlySet<HookEventName> = new Set(['PreToolUse', 'PermissionRequest', 'PreModelSwitch'])
const blockEvents: ReadonlySet<HookEventName> = new Set([
  'UserPromptSubmit', 'PostToolUse', 'PostToolBatch', 'Stop', 'PreCompact',
  'SubagentStart', 'SubagentStop', 'TaskCreated', 'TaskCompleted',
])

function blockDecision(event: HookEventName): 'deny' | 'block' | undefined {
  if (denyEvents.has(event)) return 'deny'
  if (blockEvents.has(event)) return 'block'
  return undefined
}

export function exitTwoOutput<E extends HookEventName>(event: E, reason: string): HookOutput<E> | undefined {
  const decision = blockDecision(event)
  if (decision) return { decision, reason } as HookOutput<E>
  if (reason) return { systemMessage: reason }
  return undefined
}

function reportUnknown(
  input: JsonObject, known: readonly string[],
  diagnostic: ((key: string) => void) | undefined, prefix = '',
): void {
  if (!diagnostic) return
  for (const key of Object.keys(input)) {
    if (!known.includes(key)) {
      diagnostic(prefix + key)
    }
  }
}

const specificPrefix = 'hookSpecificOutput.'
const specificFields: Partial<Record<HookEventName, readonly string[]>> = {
  UserPromptSubmit: ['updatedPrompt'],
  PreToolUse: ['permissionDecision', 'permissionDecisionReason', 'updatedInput'],
  PermissionRequest: ['decision'],
  PostToolUse: ['updatedToolOutput'],
  PreCompact: ['customInstructions'],
  PreModelSwitch: ['permissionDecision', 'permissionDecisionReason'],
}

export function mapOutput<E extends HookEventName>(
  event: E, input: JsonObject, diagnostic: HookTransportOptions['onDiagnostic'],
): HookOutput<E> {
  const report = diagnostic && ((key: string) => diagnostic({ event, key, message: 'Unknown hook output field' }))
  reportUnknown(input, [
    'continue', 'stopReason', 'suppressOutput', 'systemMessage', 'decision', 'reason', 'hookSpecificOutput',
  ], report)
  const output: JsonObject = {}
  if (typeof input.continue === 'boolean') output.continue = input.continue
  copyText(input, output, 'stopReason')
  copyText(input, output, 'systemMessage')
  if (blockDecision(event)) copyText(input, output, 'reason')

  mapLegacyDecision(event, input.decision, output)
  if (input.hookSpecificOutput === undefined) return output as HookOutput<E>

  const specific = input.hookSpecificOutput
  if (!isObject(specific) || specific.hookEventName !== event) {
    throw new HookHandlerError(`hookSpecificOutput.hookEventName must match ${event}`)
  }
  const known = ['hookEventName', ...(specificFields[event] ?? [])]
  if (contextEvents.has(event)) known.push('additionalContext')
  reportUnknown(specific, known, report, specificPrefix)
  mapSpecific(event, specific, output, report)
  return output as HookOutput<E>
}

function mapLegacyDecision(event: HookEventName, value: unknown, output: JsonObject): void {
  const decision = value === 'block' ? blockDecision(event) : explicitDecision(event, value)
  if (decision) {
    output.decision = decision
    if (value === 'block') output.reason ??= ''
  }
}

function explicitDecision(event: HookEventName, value: unknown): string | undefined {
  if (event === 'PreToolUse' && value === 'approve') return 'allow'
  if (event === 'PreToolUse' && value === 'ask') return value
  if (event === 'PermissionRequest' && value === 'abort') return value
  if (denyEvents.has(event) && (value === 'allow' || value === 'deny')) return value
  return undefined
}

function mapSpecific(
  event: HookEventName, specific: JsonObject, output: JsonObject, report: ((key: string) => void) | undefined,
): void {
  if (contextEvents.has(event)) copyText(specific, output, 'additionalContext')
  if (event === 'UserPromptSubmit') copyText(specific, output, 'updatedPrompt')
  if (event === 'PreCompact') copyText(specific, output, 'customInstructions')
  if (event === 'PreToolUse') mapPreToolUse(specific, output)
  if (event === 'PreModelSwitch') mapPreModelSwitch(specific, output)
  if (event === 'PostToolUse' && 'updatedToolOutput' in specific) {
    output.updatedResult = textBlocks(specific.updatedToolOutput)
  }
  if (event === 'PermissionRequest') mapPermission(specific.decision, output, report)
}

function mapPreModelSwitch(specific: JsonObject, output: JsonObject): void {
  const decision = specific.permissionDecision === 'ask' ? 'deny' : specific.permissionDecision
  if (decision !== 'allow' && decision !== 'deny') return
  if (output.decision === 'deny' && decision === 'allow') return
  output.decision = decision
  copyText(specific, output, 'permissionDecisionReason', 'reason')
}

function mapPreToolUse(specific: JsonObject, output: JsonObject): void {
  const decision = specific.permissionDecision
  if (output.decision === 'deny' && decision !== 'deny') return
  if (output.decision === 'ask' && decision === 'allow') return
  if (decision === 'allow' || decision === 'deny' || decision === 'ask') output.decision = decision
  copyText(specific, output, 'permissionDecisionReason', 'reason')
  if ('updatedInput' in specific) output.updatedArgs = specific.updatedInput
}

function textBlocks(value: unknown): readonly { type: 'text'; text: string }[] {
  if (Array.isArray(value) && value.every(block => isObject(block)
    && block.type === 'text' && typeof block.text === 'string')) {
    return value.map(({ text }) => ({ type: 'text', text }))
  }
  return [{ type: 'text', text: typeof value === 'string' ? value : JSON.stringify(value) }]
}

function mapPermission(value: unknown, output: JsonObject, report: ((key: string) => void) | undefined): void {
  if (!isObject(value)) return
  const { behavior, updatedInput } = value
  reportUnknown(value, ['behavior', 'updatedInput', 'message'], report, specificPrefix + 'decision.')
  const decisions = ['allow', 'deny', 'abort']
  const decision = decisions.find(item => item === behavior)
  const previousPriority = decisions.findIndex(item => item === output.decision)
  if (decision === undefined || decisions.indexOf(decision) < previousPriority) return
  output.decision = decision
  copyText(value, output, 'message', 'reason')
  if (behavior === 'allow' && updatedInput !== undefined) output.updatedArgs = updatedInput
}

function copyText(source: JsonObject, target: JsonObject, key: string, destination = key): void {
  const value = source[key]
  if (typeof value === 'string') target[destination] = value
}

export function timeoutMs(value = 60_000): number {
  if (!Number.isSafeInteger(value) || value < 1 || value > 2_147_483_647) {
    throw new HookHandlerError('Hook timeoutMs must be a positive integer within Node timer limits')
  }
  return value
}

export function maxOutputBytes(value?: number): number {
  const limit = value ?? 1024 * 1024
  if (!Number.isSafeInteger(limit) || limit < 1) {
    throw new HookHandlerError('maxOutputBytes must be a positive integer')
  }
  return limit
}
