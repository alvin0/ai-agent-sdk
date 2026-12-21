import { History } from '../../../../packages/core/src/agent/history/history.ts'
import { hasQueuedInput, deliverQueuedInput, observeModelRequestBoundary } from '../../../../packages/core/src/agent/loop/turn/model-request-boundary.ts'
import { resolveMemoryConfig } from '../../../../packages/core/src/agent/memory/memory.ts'
import { SessionInputState } from '../../../../packages/core/src/internal/rust-host/agent-session-input-state.ts'
import { loadRuntimeMemory, commitRuntimeMemory } from '../../../../packages/core/src/internal/rust-host/agent-session-memory.ts'
import { combinedSessionHooks } from '../../../../packages/core/src/internal/rust-host/agent-session-hooks.ts'
import { LifecycleRegistry } from '../../../../packages/core/src/internal/rust-host/agent-hook-registry.ts'
import { captureResumedSkillActivations, prepareSkills } from '../../../../packages/core/src/internal/rust-host/agent-session-skills.ts'
import { busOptions, busProcessors, validateRegistrations } from '../../../../packages/core/src/internal/rust-host/bus-config.ts'
import { projectTraceTree } from '../../../../packages/core/src/internal/rust-host/agent-trace.ts'
import { compositionOptions } from '../../../../packages/core/src/internal/rust-host/composition-values.ts'
import { driveTurnHook } from '../../../../packages/core/src/internal/rust-host/turn-hook.ts'

export function sessionInputRecording() {
  const history = new History()
  const state = new SessionInputState({ history: () => history, historyLimits: () => undefined, isRunning: () => true })
  const snapshots: unknown[] = []
  const read = (injected?: number) => {
    const snapshot = state.snapshotHistory()
    const rows = (entries: typeof snapshot.entries) => entries.map(entry => [
      entry.seq, entry.event.kind === 'user' ? entry.event.message.content[0] : null,
    ])
    snapshots.push({
      injected, stored: rows(history.entries()), snapshot: rows(snapshot.entries),
      frozen: Object.isFrozen(snapshot) && Object.isFrozen(snapshot.entries) && snapshot.entries.every(Object.isFrozen),
      queued: hasQueuedInput(history), unanswered: state.hasUnansweredInput(),
    })
  }
  const event = (value: unknown) => state.observeRoundBoundary(value as never)
  state.bindBoundaries()
  event({ type: 'span-start', kind: 'chat' })
  read(state.inject('queued at chat'))
  event({ type: 'text-delta' })
  event({ type: 'step-end' })
  read()
  event({ type: 'tool-call' })
  event({ type: 'step-end' })
  read()
  observeModelRequestBoundary(history, true)
  read(state.inject('queued at request'))
  const delivered = deliverQueuedInput(history)
  read()
  const outcome = {}
  event({ type: 'agent-end', outcome })
  const preservedOutcome = state.lastOutcome() === outcome
  state.reset()
  return { snapshots, delivered, preservedOutcome, clearedOutcome: state.lastOutcome() === undefined }
}

export async function sessionMemoryRecording() {
  const trace: unknown[] = []
  const signal = new AbortController().signal
  const logger = {}
  const disabled = { status: 'disabled', error: { evidence: 'unavailable' } }
  const loaded = { status: 'missing', revision: 'r1' }
  const snapshot = { version: 1 }
  const store = {
    async load(id: string, received: AbortSignal, observed: unknown) {
      trace.push(['load', id, this === store, received === signal, observed === logger])
      return loaded
    },
    async commit(id: string, input: { snapshot: unknown; expectedRevision: unknown }, received: AbortSignal, observed: unknown) {
      trace.push(['commit', id, this === store, input.snapshot === snapshot, input.expectedRevision, received === signal, observed === logger])
      return disabled
    },
  }
  const ledger = {
    modelInvocation: { logger },
    startOperation(kind: string, options: unknown) {
      trace.push(['start', kind, options, this === ledger])
      return 'memory-op'
    },
    endOperation(operation: string, status: string, ...detail: unknown[]) {
      trace.push(['end', operation, status, detail, this === ledger])
    },
  }
  const context = { signal, ledger } as never
  const limits = resolveMemoryConfig(undefined)
  const prepared = await loadRuntimeMemory(store as never, 'conversation', limits, context)
  await commitRuntimeMemory(store as never, 'conversation', { snapshot, state: prepared.state } as never, context)
  const thrown = { evidence: 'original exception' }
  let preservedError = false
  try {
    await loadRuntimeMemory({ async load() { throw thrown } } as never, 'conversation', limits, context)
  } catch (error) {
    preservedError = error === thrown
  }
  return { trace, frozen: Object.isFrozen(prepared), retained: prepared.state === loaded, preservedError }
}

export async function sessionHookRecording(): Promise<unknown> {
  const trace: unknown[] = []
  const signal = new AbortController().signal
  const user = {
    async afterToolBatch(calls: unknown, observed: AbortSignal) {
      trace.push(['batch', this === user, calls, observed === signal])
    },
    async beforeStep(context: { messages: readonly { content: unknown }[] }) {
      trace.push(['step', this === user, context.messages.map(message => message.content)])
      return { kind: 'proceed', prepend: ['extra'] }
    },
    async onRequestError() {
      trace.push(['retry', this === user])
      return 'retry'
    },
  }
  const host = {
    options: { hooks: user },
    lifecycle: { scope: {}, skills() { trace.push(['skills', this === host.lifecycle]) } },
    currentHistory: new History(),
    currentMemory: { render() { return 'memory' } },
    definition: { memory: { maxInjectedChars: 100 } },
    drainInjections() { trace.push(['drain', this === host]) },
  }
  const hooks = combinedSessionHooks(host)!
  await hooks.afterToolBatch!([] as never, signal)
  const result = await hooks.beforeStep!({ messages: [], signal } as never)
  const retry = await hooks.onRequestError!({} as never)
  const messages = result.kind === 'proceed' ? result.prepend?.map(message =>
    typeof message === 'string' ? message : message.content) : undefined
  const registry = new LifecycleRegistry([{
    PreToolUse: [{ matcher: 'read', hooks: [] }],
  }, {
    PreToolUse: [{ matcher: 'write', hooks: [], async: true }],
  }] as never)
  return {
    trace, messages, retry, count: registry.registrations('PreToolUse').length,
    matches: ['read', 'write', 'other'].map(tool => registry.matchesTool('PreToolUse', tool)),
  }
}

export async function sessionSkillRecording(): Promise<unknown> {
  const trace: unknown[] = []
  const activation = { id: 'manual', provider: 'local', source: 'project' }
  const pending = captureResumedSkillActivations({ activated: [activation] }, undefined)
  const error = { kind: 'activation failure' }
  const catalog = {
    async discover(options: { signal: AbortSignal }) {
      trace.push(['discover', this === catalog, options.signal.aborted])
    },
    summaries() { return [activation] },
    async activate(id: string) { trace.push(['activate', id]); throw error },
    clearActivations() { trace.push(['clear']) },
  }
  const context = {
    skillLookup: (signal: AbortSignal) => ({ signal }),
    clearPending: () => { trace.push(['clear-pending']) },
    accounting: {
      startOperation(kind: string) { trace.push(['start', kind]); return 'skill-op' },
      endOperation(id: string, status: string, detail: { error: unknown }) {
        trace.push(['end', id, status, detail.error === error])
      },
    },
  }
  let preservedError = false
  try {
    await prepareSkills({ id: 'agent', skillOptions: {} } as never, catalog as never, pending, context as never)
  } catch (thrown) {
    preservedError = thrown === error
  }
  return { pending, frozen: Object.isFrozen(pending) && Object.isFrozen(pending[0]), trace, preservedError }
}

export function busConfigRecording(): unknown {
  const redactor = { id: 'safe', redact() {} }
  const processor = { id: 'process', transform() {} }
  const exporter = { id: 'disk', supportedBoundaries: ['local-durable'], export() {} }
  const registration = { exporter, requirement: 'required', boundary: 'local-durable' }
  const options = busOptions({ redactors: [redactor], maxQueueEvents: 15 } as never)
  const processors = busProcessors({ processors: [processor] } as never)
  const registrations = validateRegistrations('audit' as never, [registration] as never)
  let fault
  try {
    busProcessors({ processors: [processor, processor] } as never)
  } catch (error) {
    fault = { name: (error as Error).name, message: (error as Error).message }
  }
  return {
    options, fault,
    frozen: [options.redactors, processors, registrations, registrations[0]].every(Object.isFrozen),
    retained: [Object.is(options.redactors?.[0], redactor), Object.is(processors[0], processor),
      Object.is(registrations[0]?.exporter, exporter)],
  }
}

export function agentTraceRecording(): unknown {
  const time = '2026-04-02T00:00:00.000Z'
  const trace = { traceId: 'trace', spanId: 'root', parentSpanId: null }
  const attributes = { result: [1, 2] }
  const events = [
    { type: 'span-start', trace, at: time, kind: 'invoke_agent', name: 'root', attributes },
    { type: 'span-start', trace: { ...trace, spanId: 'child', parentSpanId: 'root' }, at: time, kind: 'chat', name: 'child' },
    { type: 'span-end', trace: { ...trace, spanId: 'child' }, at: '2026-04-02T00:00:00.032Z', status: 'success', output: 'done' },
    { type: 'span-end', trace, at: 'invalid time', status: 'error', error: { type: 'Error', message: 'failed' } },
  ]
  const tree = projectTraceTree(events as never)
  const [root] = tree
  const [child] = root?.children ?? []
  return { tree, frozen: [tree, root, root?.children, child, root?.attributes].every(Object.isFrozen),
    detached: root?.attributes !== attributes }
}

export function compositionOptionsRecording() {
  const signal = new AbortController().signal
  const input = { refresh: 'force', signal }
  let reuseReceiver = false
  const result = compositionOptions<{ refresh: string; signal: AbortSignal }>('catalogOptions', input, {
    signal(value, receiver) { reuseReceiver = receiver === input; return value },
  })
  let faults = 0
  for (const invalid of [{ refresh: 'invalid' }, { get signal() { throw new Error('unexpected getter') } }]) {
    try {
      compositionOptions('catalogOptions', invalid)
    } catch (error) {
      if (error instanceof TypeError) faults++
    }
  }
  return { refresh: result.refresh, retained: result.signal === signal, reuseReceiver, frozen: Object.isFrozen(result), faults }
}

export async function turnHookRecording() {
  const trace: unknown[] = []
  const controller = new AbortController()
  const reason = { marker: 'abort' }
  const accounting = {
    startOperation(type: string) { trace.push(['start', type]); return 'hook-op' },
    endOperation(id: string, status: string, detail?: { error: unknown }) {
      const error = detail?.error as Error | undefined
      trace.push(['end', id, status, error?.name, error?.cause === reason])
    },
  }
  const options = { accounting } as never
  const value = {}
  const retained = await driveTurnHook(Promise.resolve(value), options, controller.signal, { name: 'step' }) === value
  controller.abort(reason)
  let cancelled
  try {
    await driveTurnHook(Promise.resolve(), options, controller.signal, {
      name: 'step', onCancellation(received) { trace.push(['cancel', received === reason]) },
    })
  } catch (error) {
    cancelled = [(error as Error).name, (error as Error).cause === reason]
  }
  return { trace, retained, cancelled }
}
