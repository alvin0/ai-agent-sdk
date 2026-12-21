import { requireTeamRuntime } from '../../../../packages/core/src/agent/team/team-runtime.ts'
import { createRustHost, runRustTask, type RustCallback } from '../../../../packages/core/src/internal/rust-host/index.ts'
import { ManagedSpawnQueue } from '../../../../packages/core/src/agent/team/managed-spawn-queue.ts'
import { ManagedWorkerExecution } from '../../../../packages/core/src/agent/team/managed-worker.ts'
import { keptAnswerOutcome, invalidateDraftAfterSteering } from '../../../../packages/core/src/agent/mode/support/marker.ts'
import { projectDecision, requestSummary } from '../../../../packages/core/src/agent/loop/turn/model-round-request.ts'
import { resolveFinish } from '../../../../packages/core/src/agent/loop/turn/model-round-result.ts'
import { UNCHANGED_ANSWER_MARKER as marker } from '../../../../packages/core/src/agent/loop/control-text.ts'

export function replayProjection(): unknown[] {
  const history = (id: string, producer = 'user') => ({
    id, role: 'user', source: { kind: producer, producer: 'fixture' }, content: [],
  })
  const a = history('a'), b = history('b'), c = history('c'), d = history('d', 'app'), e = history('e')
  return [
    { current: [a, b, c], proposed: [a, d] },
    { current: [b, c], proposed: [a, d, b, e] },
    { current: [c, a], proposed: [a, d, e], prepend: [b] },
    { current: [a, b, c], proposed: [a, d, c] },
  ].map(({ current, proposed, prepend }) => {
    const context = { initialMessages: [a, b], generation: 0, entries: 2,
      options: { history: { generation: () => 1, messages: () => current, entries: () => [] } } }
    const result = projectDecision(context as never, { messages: proposed, prepend } as never)
    return { original: ['a', 'b'], current: current.map(message => message.id),
      proposed: proposed.map(({ id, source }) => ({ id, app: source.kind === 'app' })),
      prepend: prepend?.map(message => message.id) ?? [], result: result.map(message => message.id) }
  })
}

export function replayDraft() {
  return [
    { text: marker, completion: true, markerReply: true, draft: 'earlier' },
    { text: marker, completion: false, markerReply: true, draft: 'orphaned' },
    { text: marker, completion: false, resolved: '', draft: 'ignored' },
    { text: ` ${marker}   answer😀 `, completion: false },
    { text: '<<deep-mode:', completion: false, markerCut: true, draft: 'kept' },
    { text: '\uFEFF', completion: true, markerCut: true, draft: 'kept' },
  ].map(input => {
    const state = { completion: input.completion ? {} : undefined, markerReply: input.markerReply ?? false,
      markerCut: input.markerCut ?? false, draftAnswer: input.draft, resolvedMarkerAnswer: input.resolved }
    const outcome = { text: input.text }
    const result = keptAnswerOutcome(outcome as never, state as never)
    return { input, text: result.text, same: result === outcome }
  })
}

export function replaySteering() {
  return ['user', 'app', 'agent-message', 'a2a-message'].map(kind => {
    const state = { completion: {}, completionSeq: 1, draftAnswer: 'draft', draftSeq: 0 }
    const entries = [{ event: { kind: 'assistant' } }, { event: { kind: 'user', message: { source: { kind } } } }]
    invalidateDraftAfterSteering(state as never, { entries: () => entries } as never)
    return { kind, retainedCompletion: state.completion !== undefined, retainedDraft: state.draftAnswer !== undefined }
  })
}

export function replayFinish() {
  const failure = { code: 'INVALID_TOOL_CALL', message: 'bad call' }
  return (['stop', 'tool-calls', 'aborted', 'error', 'max-tokens'] as const).flatMap(kind => [false, true].map(stripped => {
    const finish = { kind }
    const result = resolveFinish(finish as never, stripped ? undefined : failure, stripped)
    return { kind, stripped, invalid: !stripped, result: result.kind, same: result === finish }
  }))
}

export async function replayWorker(scenario: string) {
  const trace: unknown[] = []
  const runtime = {
    request: { name: 'worker' }, status: scenario === 'closed' ? 'closed' : 'running', closing: false,
    session: { definition: { id: 'fixture' }, conversationId: 'conversation' }, evidence: {},
    controller: new AbortController(), deadline: new AbortController().signal,
    markSettled() { trace.push('settle') },
  }
  const host = {
    options: { requireWorkerText: true },
    team: { recordOutcome(_: string, outcome: unknown) { trace.push(outcome) } },
    workerTimeoutMs: 10,
    async notifyLead() { trace.push('notify') },
    async releaseDependents() { trace.push('release') },
  }
  const execution = new ManagedWorkerExecution(host as never)
  const follow = Reflect.get(execution, 'followWorker') as (worker: unknown, running: Promise<unknown>) => Promise<void>
  let resolve!: (value: unknown) => void, reject!: (reason: unknown) => void
  const running = new Promise<unknown>((done, failed) => { resolve = done; reject = failed })
  const watching = follow.call(execution, runtime, running)
  if (scenario === 'reject') reject(new Error('runner failed'))
  else if (scenario === 'deadline') reject(new DOMException('expired', 'TimeoutError'))
  else resolve({ text: scenario === 'empty' ? '' : 'answer', outcome: { completed: scenario !== 'failed',
    reason: scenario === 'failed' ? { kind: 'error', failure: { message: 'provider failed' } } : { kind: 'completed' } } })
  await watching
  return { scenario, status: runtime.status, evidence: runtime.evidence, trace }
}

export function replayQueue() {
  const controller = new AbortController()
  const trace: string[] = []
  let free = 0
  const queue = new ManagedSpawnQueue(controller.signal, () => free)
  for (const name of ['one', 'two', 'three']) {
    const prepared = { queued: true, controller: new AbortController() }
    queue.enqueue(prepared, controller.signal, async () => {
      trace.push(`start:${name}:${String(prepared.queued)}`)
      free--
    }, () => { trace.push(`cancel:${name}`) })
    if (name === 'two') prepared.controller.abort()
  }
  queue.drain()
  free = 1
  queue.drain()
  free = 1
  queue.drain()
  return { trace, size: queue.size }
}

export function replayRequestSummary() {
  const message = (id: string, content: unknown[]) => ({ id, role: 'assistant', source: { kind: 'app' }, content })
  const input = {
    system: ' \uFEFF instructions \n\t  example ',
    tools: [{ name: 'demo' }], toolChoice: 'auto',
    messages: [
      ...Array.from({ length: 8 }, (_, index) => message(String(index), [])),
      message('summary', [{ type: 'text', text: 'hi' }, { type: 'tool-call', name: 'demo', arguments: 'a \n b' },
        { type: 'tool-result', content: [{ type: 'text', text: 'result' }] },
        { type: 'extension' }, { type: 'reasoning', text: 'why' }]),
      message('trimmed', [{ type: 'text', text: 'A'.repeat(599) + '😀Z' }]),
    ],
  }
  return [input, {}].map(request => ({ request, result: requestSummary(request as never) }))
}

export async function replaySpawn(scenario: string) {
  const held = scenario === 'held'
  const failure = Symbol('worker factory failed')
  const trace: string[] = held ? ['request'] : []
  const log = (...events: string[]): null => {
    trace.push(...events)
    return null
  }
  const callbacks = new Map<string, RustCallback>([
    ['define', () => {
      if (!held) log('scopes')
      log('definition')
      if (scenario === 'fail') throw failure
      return null
    }],
    ['sessionOptions', () => log('options')],
    ['register', () => log('session', 'runtime', 'registered')],
    ['deliver', () => log('deliver')],
    ['objective', () => log('objective')],
    ['held', () => { log('hold'); return held }],
    ['startWorker', () => log('start')],
    ['accepted', () => log('accept')],
    ['spawnFailed', () => { log('fail'); return false }],
    ['finishPreparing', () => log('finish')],
    ['drain', () => log('drain')],
  ])
  let rejected = false
  try {
    await runRustTask(requireTeamRuntime().teamWorkerTask('spawn'), createRustHost({ callbacks }), { opaqueErrors: true })
  } catch (error) {
    if (error !== failure) throw error
    rejected = true
  }
  return { scenario, trace, rejected }
}
