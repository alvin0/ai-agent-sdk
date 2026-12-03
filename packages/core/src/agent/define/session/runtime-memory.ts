import { AgentMemory, type AgentMemoryConfig, type AgentMemorySnapshot } from '../../memory/memory.ts'
import type { RunLedger } from '../../accounting/ledger.ts'
import type { RunAccountingPort } from '../../accounting/contracts.ts'
import type { MemoryLoadState, RuntimeMemoryPersistence } from '../../memory/persistence-types.ts'
import { createUserMessage, type UserMessage } from '../../../message/index.ts'
import type { History } from '../../history/history.ts'
import type { HistoryEntry, SurfaceOp } from '../../history/types.ts'
import { isUserMessage } from './common.ts'

export interface PreparedRuntimeMemory {
  readonly state: MemoryLoadState
  readonly memory?: AgentMemory
}

export async function loadRuntimeMemory(
  persistence: RuntimeMemoryPersistence,
  conversationId: string,
  limits: AgentMemoryConfig,
  context: { signal: AbortSignal; ledger: RunLedger },
): Promise<PreparedRuntimeMemory> {
  const { signal, ledger } = context
  const logger = ledger.modelInvocation.logger
  if (logger === undefined) throw new Error('runtime memory logger is unavailable')
  const operation = ledger.startOperation('memory', { data: { action: 'load' } })
  try {
    const state = await persistence.load(conversationId, signal, logger)
    const memory = state.status === 'loaded'
      ? AgentMemory.fromSnapshot(state.snapshot, limits)
      : undefined
    ledger.endOperation(operation, state.status === 'disabled' ? 'error' : 'success',
      state.status === 'disabled' ? { error: state.error } : {})
    return Object.freeze({ state, ...(memory === undefined ? {} : { memory }) })
  } catch (error) {
    ledger.endOperation(operation, signal.aborted ? 'aborted' : 'error')
    throw error
  }
}

export async function commitRuntimeMemory(
  persistence: RuntimeMemoryPersistence,
  conversationId: string,
  input: { snapshot: AgentMemorySnapshot; state: Exclude<MemoryLoadState, { readonly status: 'disabled' }> },
  context: { signal: AbortSignal; ledger: RunLedger },
): Promise<void> {
  const { snapshot, state } = input
  const { signal, ledger } = context
  const logger = ledger.modelInvocation.logger
  if (logger === undefined) throw new Error('runtime memory logger is unavailable')
  const operation = ledger.startOperation('memory', { data: { action: 'commit' } })
  try {
    const committed = await persistence.commit(
      conversationId, { snapshot, expectedRevision: state.revision }, signal, logger,
    )
    ledger.endOperation(operation, committed.status === 'disabled' ? 'error' : 'success',
      committed.status === 'disabled' ? { error: committed.error } : {})
  } catch (error) {
    ledger.endOperation(operation, signal.aborted ? 'aborted' : 'error')
    throw error
  }
}

export function renderRuntimeMemory(
  memory: AgentMemory,
  maxInjectedChars: number,
  accounting?: RunAccountingPort,
): readonly UserMessage[] {
  const operation = accounting?.startOperation('memory', { data: { action: 'render' } })
  try {
    const content = memory.render(maxInjectedChars)
    if (operation !== undefined) accounting?.endOperation(operation, 'success')
    return content.length === 0 ? [] : [createUserMessage({
      source: { kind: 'app', producer: 'agent-task-memory' },
      content: [{ type: 'text', text: content }],
    })]
  } catch (error) {
    if (operation !== undefined) accounting?.endOperation(operation, 'error', { error })
    throw error
  }
}

export function captureResumedObjective(
  memory: AgentMemory,
  history: History,
  enabled: boolean,
): void {
  if (!enabled) return
  const entries = history.entries()
  const entry = entries.find(isObjectivePrompt)
  if (!entry) return
  if (history.generation() === 0) {
    memory.captureOriginalObjective(entry.event.message)
    return
  }
  let seq = entry.seq
  let current = entry.event.message
  const originals: UserMessage[] = []
  // Prompt rewrites replace one user message in the surface while retaining the
  // original log entry. Follow that lineage across snapshots and successive rewrites.
  for (let index = entry.seq; index < entries.length; index++) {
    const next = entries[index]!
    if (!replacesOne(next.surfaceOp, seq) || !isObjectivePrompt(next)) continue
    originals.push(current)
    current = next.event.message
    seq = next.seq
  }
  if (originals.length) memory.rewriteCapturedObjective(originals, current)
  memory.captureOriginalObjective(current)
}

function isObjectivePrompt(
  entry: HistoryEntry,
): entry is HistoryEntry & { event: { kind: 'user'; message: UserMessage } } {
  return entry.event.kind === 'user' && isUserMessage(entry.event.message) && entry.event.message.source.kind === 'user'
}

function replacesOne(operation: SurfaceOp, seq: number): boolean {
  if (operation === 'append') return false
  if (operation.targets) return operation.targets.length === 1 && operation.targets[0] === seq
  return operation.from === seq && operation.to === seq
}
