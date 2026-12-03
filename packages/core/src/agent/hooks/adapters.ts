import { createUserMessage, type UserMessage, type ContentBlock, type Message } from '../../message/index.ts'
import type { History } from '../history/history.ts'
import type { SurfaceOp } from '../history/types.ts'
import { normalizeToolPairing } from '../history/normalize.ts'
import type { TurnEndContext, TurnHooks } from '../loop/events.ts'
import type { AgentRunEvent } from '../mode/run-agent.ts'
import type { ToolCallContext, ToolInterceptor } from '../tool/pipeline.ts'
import { DEFAULT_STOP_HOOK_CONTINUATION_LIMIT } from './types.ts'
import { hookContext, hookStopped, type LifecycleScope } from './registry.ts'

const workerStops = new WeakSet<LifecycleScope>()
const continuedWorkers = new WeakSet<LifecycleScope>()

function toolIdentity(call: ToolCallContext) {
  return {
    toolCallId: call.callId, toolName: call.toolName, args: call.args,
    ...(call.parentCallId === undefined ? {} : { parentCallId: call.parentCallId }),
  }
}

export function lifecycleInterceptor(scope: LifecycleScope, hasApprover: boolean): ToolInterceptor {
  const duration = new WeakMap<ToolCallContext, number>()
  return {
    name: 'lifecycle-hooks',
    rewritesArguments: call => scope.registry.matchesTool('PreToolUse', call.toolName)
      || scope.registry.matchesTool('PermissionRequest', call.toolName),
    before: async (call, next) => {
      const output = await scope.fire('PreToolUse', { ...toolIdentity(call), rawArguments: call.rawArguments },
        call.signal, { turn: call.turn, step: call.step })
      scope.assertRunning()
      if (output.decision === 'deny') {
        return { kind: 'deny', reason: output.reason ?? 'tool denied by hook', by: 'hook' }
      }
      if (output.updatedArgs !== undefined) call.replaceArgs?.(output.updatedArgs)
      const inner = await next()
      if (output.decision === 'ask' && inner.kind === 'allow') return output.reason === undefined
        ? { kind: 'ask' } : { kind: 'ask', reason: output.reason }
      return inner
    },
    permission: async (call, reason) => {
      const answer = await scope.fire('PermissionRequest', { ...toolIdentity(call),
        ...(reason === undefined ? {} : { reason }) }, call.signal)
      scope.assertRunning()
      if (hasApprover && answer.decision === undefined) {
        await scope.fire('Notification', {
          notificationType: 'approval-pending', message: 'Awaiting approval for ' + call.toolName,
        }, call.signal)
        scope.assertRunning()
      }
      return { ...answer, by: 'hook' }
    },
    denied: async (call, reason, by) => {
      await scope.fire('PermissionDenied', { ...toolIdentity(call), reason, by }, call.signal)
      scope.assertRunning()
    },
    around: async (call, next) => {
      scope.assertRunning()
      const start = performance.now()
      try { return await next() } finally { duration.set(call, performance.now() - start) }
    },
    after: async (call, result, next) => {
      const inner = await next()
      const durationMs = duration.get(call)
      const input = { ...toolIdentity(call), result, ...(durationMs === undefined ? {} : { durationMs }) }
      if (result.isError) {
        await scope.fire('PostToolUseFailure', { ...input, error: result.error }, call.signal)
        scope.assertRunning()
        return inner
      }
      const output = await scope.fire('PostToolUse', input, call.signal)
      scope.assertRunning()
      if (inner.kind === 'block') return inner
      if (output.decision === 'block') return { kind: 'block',
        feedback: [{ type: 'text', text: output.reason ?? 'tool result blocked by hook' }] }
      if (output.updatedResult !== undefined) return { kind: 'replace', content: output.updatedResult }
      return inner
    },
  }
}

export async function submitPrompt(
  scope: LifecycleScope, message: UserMessage, signal = scope.signal,
): Promise<UserMessage> {
  const prompt = message.content.flatMap(block => block.type === 'text' ? [block.text] : []).join('\n')
  const output = await scope.fire('UserPromptSubmit', { prompt, message }, signal)
  signal.throwIfAborted()
  scope.assertRunning()
  if (output.decision === 'block') throw hookStopped(output.reason ?? 'user prompt blocked by hook')
  if (output.updatedPrompt === undefined) return message
  let replaced = false
  const content = message.content.flatMap<ContentBlock>(block => {
    if (block.type !== 'text') return [block]
    if (replaced) return []
    replaced = true
    return [{ type: 'text' as const, text: output.updatedPrompt! }]
  })
  if (!replaced) content.unshift({ type: 'text', text: output.updatedPrompt })
  return createUserMessage({ source: message.source, content })
}

const inspectedInputs = new WeakMap<History, WeakSet<Message>>()

function markPrompt(history: History, message: Message): void {
  let known = inspectedInputs.get(history)
  if (known === undefined) { known = new WeakSet(); inspectedInputs.set(history, known) }
  known.add(message)
}

export function appendInspectedPrompt(history: History, message: UserMessage, surfaceOp?: SurfaceOp): void {
  const { event } = history.append({ kind: 'user', message }, surfaceOp)
  if (event.kind === 'user') markPrompt(history, event.message)
}

function pendingPrompts(history: History) {
  const surface = history.surface()
  const previousAnswer = surface.findLastIndex(node => node.message.role === 'assistant')
  return surface.slice(previousAnswer + 1).flatMap(({ seq, message }) =>
    message.role === 'user' && message.source.kind === 'user' && !inspectedInputs.get(history)?.has(message)
      ? [{ seq, message: message as UserMessage }] : [])
}

export function hasPendingPrompts(history: History): boolean {
  return pendingPrompts(history).length > 0
}

export async function inspectPendingPrompts(
  scope: LifecycleScope, history: History, signal = scope.signal,
): Promise<void> {
  if (scope.registry.registrations('UserPromptSubmit').length === 0) return
  for (const { seq, message } of pendingPrompts(history)) {
    const rewritten = await submitPrompt(scope, message, signal)
    if (rewritten === message) markPrompt(history, message)
    else appendInspectedPrompt(history, rewritten, { op: 'replace', from: seq, to: seq })
  }
}

export function lifecycleTurnHooks(
  scope: LifecycleScope, user: TurnHooks | undefined, history: History, deepReady: () => boolean,
): TurnHooks {
  let continuations = 0
  const noticed = new Set<string>()
  let completionObserved = false
  return {
    ...user,
    beforeStep: async context => {
      scope.setPosition({ turn: context.turn, step: context.step })
      completionObserved = false
      workerStops.delete(scope)
      const generation = history.generation()
      await inspectPendingPrompts(scope, history, context.signal)
      const refreshed = generation === history.generation() ? context : {
        ...context, messages: normalizeToolPairing(history.messages()), snapshot: history.snapshot(),
      }
      await notifyBudgetWarnings(scope, refreshed.messages, noticed, context.signal)
      scope.assertRunning()
      const decision = await user?.beforeStep?.(refreshed) ?? { kind: 'proceed' }
      scope.assertRunning()
      await inspectPendingPrompts(scope, history, context.signal)
      context.signal.throwIfAborted()
      if (decision.kind === 'proceed') {
        for (const message of await scope.flush()) history.append({ kind: 'user', message })
      }
      return decision
    },
    afterToolBatch: async (calls, signal) => {
      await user?.afterToolBatch?.(calls, signal)
      const output = await scope.fire('PostToolBatch', { calls }, signal)
      scope.assertRunning()
      if (output.decision === 'block') throw hookStopped(output.reason ?? 'tool batch blocked by hook')
    },
    beforeCompletion: async context => {
      const decision = await user?.beforeCompletion?.(context)
      if (decision !== undefined || !deepReady()) return decision
      const stopHookActive = continuations > 0
      const output = await stop(scope, context, stopHookActive)
      const worker = await workerStop(scope, context.outcome.text, stopHookActive, context.signal)
      completionObserved = true
      scope.assertRunning()
      if (continuations >= DEFAULT_STOP_HOOK_CONTINUATION_LIMIT) return
      const reason = await continuationReason(scope, output, worker)
      if (reason === undefined) return
      continuations++
      continuedWorkers.add(scope)
      return { kind: 'continue', messages: [hookContext(reason)] }
    },
    onTurnEnd: async context => {
      const decision = await user?.onTurnEnd?.(context)
      if (!completionObserved && !context.canContinue && context.outcome.reason.kind === 'completed' && deepReady()) {
        await stop(scope, context, continuations > 0)
        scope.assertRunning()
      }
      return decision
    },
  }
}

async function stop(scope: LifecycleScope, context: TurnEndContext, stopHookActive: boolean) {
  const output = await scope.fire('Stop', {
    reason: context.outcome.reason, lastAssistantMessage: context.outcome.text, stopHookActive,
  }, context.signal)
  context.signal?.throwIfAborted()
  return output
}

async function continuationReason(
  scope: LifecycleScope, stopResult: { decision?: 'block'; reason?: string },
  worker: { decision?: 'block'; reason?: string } | undefined,
): Promise<string | undefined> {
  const blockedByStop = stopResult.decision === 'block'
  const blocked = blockedByStop ? stopResult : worker
  if (blocked?.decision !== 'block') return undefined
  const reason = blocked.reason ?? 'A lifecycle hook requested more work.'
  await scope.notify(blockedByStop ? 'Stop' : 'SubagentStop', reason)
  return reason
}

async function workerStop(
  scope: LifecycleScope, lastAssistantMessage: string, stopHookActive: boolean, signal?: AbortSignal,
) {
  const { agentId, agentType } = scope.identity
  if (agentId === undefined) return undefined
  workerStops.add(scope)
  const output = await scope.fire('SubagentStop', {
    agentId, ...(agentType === undefined ? {} : { agentType }),
    lastAssistantMessage, stopHookActive,
  }, signal ?? (scope.signal.aborted ? new AbortController().signal : scope.signal))
  signal?.throwIfAborted()
  return output
}

export async function finishWorkerLifecycle(scope: LifecycleScope, text: string): Promise<void> {
  if (scope.workerStarted && !workerStops.has(scope)) await workerStop(scope, text, continuedWorkers.has(scope))
}

async function notifyBudgetWarnings(
  scope: LifecycleScope, messages: readonly Message[], noticed: Set<string>, signal: AbortSignal,
): Promise<void> {
  for (const message of messages) {
    if (message.source.kind !== 'app' || !/^tool-loop-(token|step|budget)-guard$/.test(message.source.producer)
      || noticed.has(message.id)) continue
    noticed.add(message.id)
    await scope.fire('Notification', { notificationType: 'budget-warning',
      message: message.content.flatMap(block => block.type === 'text' ? [block.text] : []).join('\n') }, signal)
  }
}

export async function notifyFromEvent(scope: LifecycleScope, event: AgentRunEvent): Promise<void> {
  if (event.type === 'turn-end') await finishWorkerLifecycle(scope, event.outcome.text)
  if (scope.signal.aborted) return
  if (event.type !== 'user-input-request' && event.type !== 'turn-end') return
  if (event.type === 'user-input-request') await scope.fire('Notification', {
    notificationType: 'user-input-requested', message: 'The agent requested user input',
  })
  if (event.type === 'turn-end' && event.outcome.reason.kind === 'error') await scope.fire('StopFailure', {
    reason: event.outcome.reason, error: event.outcome.reason.failure,
  })
  if (event.type === 'turn-end' && event.outcome.reason.kind === 'budget-exhausted') await scope.fire('Notification', {
    notificationType: 'budget-warning', message: `Run budget exhausted: ${event.outcome.reason.budget}`,
  })
  scope.assertRunning()
}
