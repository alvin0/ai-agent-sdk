import { expect, it } from 'vitest'
import { defineAgent } from '../../../packages/core/src/agent/index.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'
import { flow } from "../../../packages/core/src/internal/rust-host/run-engine-session.ts"
const finishDrive = (owner: object, state: object, effects: object, signal: AbortSignal, success: object, run: () => Promise<unknown>) =>
  flow<Promise<unknown>>("finishDrive", owner, state, effects, signal, success, run)
import { fixture } from '../helpers/team-batch-fixture.ts'

it('retains factory order and getter failures without adopting the synchronous definition or serializing the overlay', async () => {
  const calls: string[] = []
  const failure = new Error('overlay getter')
  const worker = defineAgent({ id: 'audit', provider: 'test', model: 'gpt-6-luna', instructions: 'Review.' })
  const source = new Proxy(worker, {
    get(target, key, receiver) {
      if (key === 'then') calls.push('source.then')
      return Reflect.get(target, key, receiver)
    },
  })
  const overlay = Object.defineProperty({
    get compaction(): false { calls.push('compaction'); throw failure },
    get tools(): never { throw new Error('late getter') },
  }, 'then', { get() { calls.push('overlay.then'); return undefined } })
  const { team } = fixture({
    workerFactory() { calls.push('source'); return source },
    workerSessionOptionsFactory() { calls.push('overlay'); return overlay },
  })
  await expect(team.spawn({ name: 'audit', task: 'Review', context: 'fresh' })).rejects.toBe(failure)
  expect(calls).toEqual(['source', 'source.then', 'overlay', 'overlay.then', 'overlay.then', 'compaction'])
})

it.each([true, false])('reads only the retained store selected for shared=%s', sharedMemory => {
  const log: string[] = []
  const previous = {}
  const snapshot = { get memory() { log.push('checkpoint'); return previous } }
  const store = {
    get snapshot() {
      log.push('method')
      return function(this: unknown) {
        expect(this).toBe(store)
        log.push('snapshot')
        return undefined
      }
    },
  }
  const state = {
    get sharedMemory() { log.push('shared'); return sharedMemory },
    get memory() { log.push('live'); return store },
    get closedMemory() { log.push('closed'); return store },
  }
  const result = requireRustRuntime().coreJsGlue('sessionHooks', ['retainedSnapshot', state, snapshot]) as typeof snapshot
  expect(log).toEqual(['shared', sharedMemory ? 'live' : 'closed', 'checkpoint', 'method', 'snapshot'])
  expect(result.memory).toBe(previous)
  expect(Object.isFrozen(result)).toBe(true)
})

it('does not inspect an aborted factory failure and contains a throwing diagnostic getter', () => {
  const reads: string[] = []
  const cause = Object.defineProperty(new Error(), 'message', {
    get() { reads.push('message'); throw new Error('unreadable') },
  })
  const outcome = (aborted: boolean) => requireRustRuntime().coreJsGlue('diagnosticError', ['workerSetup', cause, aborted])
  expect(outcome(true)).toEqual({ kind: 'cancelled' })
  expect(reads).toEqual([])
  expect(outcome(false)).toEqual({ kind: 'failed', message: '<unrenderable value>' })
  expect(reads).toEqual(['message'])
})

it('checks report presence after SessionEnd mutates the rejection and reads it once', async () => {
  const order: string[] = []
  const report = {}
  const original = Object.assign(new Error('interrupted'), { code: 'LIFECYCLE_HOOK_STOP' })
  const reason = new Proxy(original, {
    has(target, key) {
      if (key === 'report') order.push('has')
      return Reflect.has(target, key)
    },
  })
  const lifecycle = {
    metadata: [],
    close() {
      order.push('end')
      Object.defineProperty(original, 'report', { get() { order.push('get'); return report } })
    },
  }
  const result = finishDrive({} as never, { active: { controller: new AbortController() }, lifecycle } as never,
    { async close() { order.push('close') } } as never, new AbortController().signal,
    { lease: 'unconfigured', published: 'report', pending: 'propagate', aborted: 'report', caller: true },
    () => Promise.reject(reason))
  const failure = await result.catch((error: unknown) => error) as { cause: unknown; report: unknown }
  expect(order).toEqual(['end', 'has', 'get', 'close'])
  expect(failure.cause).toBe(reason)
  expect(failure.report).toBe(report)
})
