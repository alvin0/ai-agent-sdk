import type { AgentRunEvent, RunAgentOptions } from '../mode/run-agent.ts'
import { hookError, LifecycleRegistry, LifecycleScope } from './registry.ts'
import { finishWorkerLifecycle } from './adapters.ts'
import { beginStandaloneLifecycle, endStandaloneLifecycle } from './session.ts'

type Emitter = (event: AgentRunEvent) => Promise<void>
type Driver = (options: RunAgentOptions, signal: AbortSignal, emit: Emitter) => Promise<void>

function standaloneScope(options: RunAgentOptions, signal: AbortSignal, emit: Emitter): LifecycleScope | undefined {
  if (options.lifecycleHooks === undefined) return undefined
  const conversationId = options.trace?.conversationId
  const runId = options.accounting?.runId
  return new LifecycleScope(new LifecycleRegistry(options.lifecycleHooks), {
    ...(conversationId === undefined ? {} : { conversationId }),
    ...(runId === undefined ? {} : { runId }),
  }, signal, {
    emit, ...(options.accounting === undefined ? {} : { accounting: options.accounting }),
    ...(options.logger === undefined ? {} : { logger: options.logger }),
  })
}

async function notifyFailure(scope: LifecycleScope, error: unknown): Promise<void> {
  const info = hookError(error)
  if (['LIFECYCLE_HOOK_STOP', 'LIFECYCLE_MODEL_SWITCH_DENIED'].includes(info.code ?? '')) return
  await scope.fire('StopFailure', { error: info, reason: {
    kind: 'error', failure: { code: info.code ?? 'TURN_RUNTIME_ERROR', message: info.message },
  } })
}

export function driveWithLifecycle(
  options: RunAgentOptions, signal: AbortSignal, emit: Emitter, drive: Driver,
): Promise<void> {
  const scope = options.lifecycleScope ?? standaloneScope(options, signal, emit)
  if (scope === undefined) return drive(options, signal, emit)
  return driveScoped(options, signal, { scope, emit, drive })
}

async function driveScoped(
  options: RunAgentOptions, signal: AbortSignal, context: { scope: LifecycleScope; emit: Emitter; drive: Driver },
): Promise<void> {
  const { scope, emit, drive } = context
  const standalone = options.lifecycleScope === undefined
  let failed = false
  try {
    if (standalone) await beginStandaloneLifecycle(options, scope)
    await drive({ ...options, lifecycleScope: scope }, signal, async event => {
      if (event.type === 'agent-end') failed = event.outcome.reason.kind === 'error'
      await emit(event)
    })
  } catch (error) {
    failed = !signal.aborted
    await finishWorkerLifecycle(scope, '')
    if (failed) await notifyFailure(scope, error)
    throw error
  } finally {
    if (standalone) {
      try { await endStandaloneLifecycle(scope, failed) } finally { scope.discardBackground() }
    }
  }
}
