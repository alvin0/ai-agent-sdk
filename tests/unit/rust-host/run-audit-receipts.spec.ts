import { afterEach, expect, it, vi } from 'vitest'
import { leadSynthesis } from '../../../packages/core/src/internal/rust-host/run-lead-synthesis.ts'
import { admitLifecycle, prepareSources } from '../../../packages/core/src/internal/rust-host/run-callbacks.ts'
import * as binding from '../../../packages/core/src/internal/rust-host/run-effect-binding.ts'
import { finishDetached, releaseEffects } from '../../../packages/core/src/internal/rust-host/run-effect-lifetime.ts'
import { runInlineAgentHost } from '../../../packages/core/src/internal/rust-host/run-turn-port.ts'
import * as channels from '../../../packages/core/src/internal/rust-host/run-channels.ts'
import * as scopes from '../../../packages/core/src/internal/rust-host/run-abort-scope.ts'
import * as engine from '../../../packages/core/src/internal/rust-host/run-engine-effects.ts'
import * as input from '../../../packages/core/src/internal/rust-host/run-turn-input.ts'
import * as lifecycle from '../../../packages/core/src/internal/rust-host/run-lifecycle-admission.ts'
import { History } from '../../../packages/core/src/agent/history/history.ts'
import { ModelRegistry } from '../../../packages/core/src/runtime/registry.ts'

function open() {
  return runInlineAgentHost({
    config: { provider: 'offline', model: 'gpt-6-luna' }, registry: new ModelRegistry(), history: new History(),
    lifecycleHooks: {},
  })
}

afterEach(() => { vi.restoreAllMocks() })

function joinLead(step: object, wait = vi.fn(), end = vi.fn()) {
  const engine = {
    advanceLeadJoin(input: string) {
      return JSON.stringify(JSON.parse(input).open ? { kind: 'start', invocation: 1, invalid: 'Unknown lead join step' } : { order: [], step })
    },
    endLeadJoin(input: string) {
      if (JSON.parse(input).kind.settled.timeout) end()
      return JSON.stringify({ order: [], members: [] })
    },
  }
  return leadSynthesis(engine as never, {} as never, { wait } as never).run(async () => ({} as never), undefined)
}

it('keeps one deadline per join and rejects unrelated failures even after expiry', async () => {
  const deadline = new AbortController()
  const timeout = vi.spyOn(AbortSignal, 'timeout').mockReturnValue(deadline.signal)
  const unrelated = new Error('other')
  const expired = vi.fn()
  const wait = vi.fn().mockResolvedValueOnce(undefined).mockImplementationOnce(() => {
    deadline.abort()
    return Promise.reject(unrelated)
  })
  await expect(joinLead({
    action: { op: 'callUser', key: 'wait', args: [[]] }, signal: true, save: false, timeoutMs: 100, caller: true,
    deadline: { op: 'callUser', key: 'expire', args: [] }, rejected: { op: 'throw', key: 'original' },
  }, wait, expired)).rejects.toBe(unrelated)
  expect(timeout).toHaveBeenCalledTimes(1)
  expect(expired).not.toHaveBeenCalled()
})

it('rejects unknown join and turn dispositions', async () => {
  await expect(joinLead({ kind: 'unknown' })).rejects.toThrow('Unknown lead join')
  vi.spyOn(channels, 'turnChannel').mockReturnValue({
    start: () => ({ turnExit: { kind: 'unknown' } }),
  } as never)
  const turn = open()
  await expect(turn[Symbol.asyncIterator]().next()).rejects.toThrow('Unknown turn exit')
})

it('reads then once and routes throwing accessors and synchronous discovery to failed', async () => {
  const error = new Error('accessor')
  const failed = vi.fn(() => ({ kind: 'failure' } as never))
  const receipt = vi.spyOn(binding, 'effectReceipt')
  let reads = 0
  receipt.mockReturnValueOnce({ get then() { reads++; return (resolve: (reply: number) => void) => resolve(42) } })
  const effect = { id: 1 } as never
  const signal = new AbortController().signal
  expect(await admitLifecycle(effect, undefined, signal, undefined, failed)).toMatchObject({ reply: 42 })
  expect(reads).toBe(1)
  receipt.mockReturnValueOnce({ get then() { throw error } })
  expect(await admitLifecycle(effect, undefined, signal, undefined, failed)).toMatchObject({ kind: 'failure' })
  prepareSources(effect, { discoverSkills() { throw error } } as never, [], vi.fn(), () => undefined, failed)
  expect(failed.mock.calls).toEqual([[1, error], [1, error]])
})

it('runs all turn releases and preserves the first exception', async () => {
  const first = new Error('scope')
  const steps: string[] = []
  const fail = (key: string) => () => { steps.push(key); throw key === 'scope' ? first : new Error(key) }
  vi.spyOn(scopes, 'runAbortScope').mockImplementation(controller => ({ signal: controller.signal, dispose: fail('scope') }))
  vi.spyOn(input, 'openTurnInput').mockReturnValue(fail('input'))
  vi.spyOn(lifecycle, 'endLifecycleEffect').mockImplementation(fail('end'))
  const effects = engine.runEffects
  vi.spyOn(engine, 'runEffects').mockImplementation((...args) => ({ ...effects(...args), close: fail('effects') }))
  vi.spyOn(channels, 'turnChannel').mockImplementation((port, start) => {
    Object.defineProperty(port, 'free', { value: fail('engine') })
    Object.defineProperty(port, 'startTurn', { value: () => JSON.stringify({
      turnPull: true, events: [{ type: 'text-delta', text: 'one' }],
    }) })
    return { start, abort: () => ({ turnExit: { kind: "aborted" } }) } as never
  })
  const events = open()[Symbol.asyncIterator]()
  expect((await events.next()).done).toBe(false)
  await expect(events.return!()).rejects.toBe(first)
  expect(steps).toEqual(['scope', 'end', 'effects', 'input', 'engine'])
})

it('drains the model, tool batch and around cleanup after release fails', async () => {
  const first = new Error('release')
  let reject!: (error: unknown) => void
  const closing = new Promise<void>((_, fail) => { reject = fail })
  const dispose = vi.fn()
  const batch = { drain: vi.fn(async () => { throw new Error('drain') }), dispose }
  const model = { close: vi.fn(async () => { throw new Error('model') }) }
  const release = vi.fn()
  const result = releaseEffects({ release() { throw first } }, {
    timers: new Map(), inFlightTools: new Set([1]), scope: () => ({}), release,
  } as never, model as never, batch.drain, batch.dispose, undefined, () => undefined, () => closing)
  await Promise.resolve()
  expect(model.close).toHaveBeenCalledOnce()
  expect(batch.drain).not.toHaveBeenCalled()
  reject(new Error('around'))
  await expect(result).rejects.toBe(first)
  for (const fn of [release, batch.drain, dispose]) expect(fn).toHaveBeenCalledOnce()
})

it('disposes a detached scope when close throws without an unhandled rejection', async () => {
  const dispose = vi.fn()
  finishDetached({ port: { finishDetached: () => Promise.reject(1), close() { throw new Error('close') } },
    scope: { dispose } } as never, {} as never, {} as never)
  await new Promise(resolve => setTimeout(resolve, 0))
  expect(dispose).toHaveBeenCalledOnce()
})

it('releases every timer and program after a thrown undefined, keeping the first failure', async () => {
  const calls: string[] = []
  const programs = {
    closes: new Map([[1, () => { calls.push('child'); throw Error('late') }]]),
    retained: new Map([['id', 'value']]),
  }
  const leases = {
    timers: new Map([[1, true], [2, true]]), programs, inFlightTools: new Set(),
    retireTimer(slot: number) { calls.push(String(slot)); if (slot === 1) throw undefined },
    release() { calls.push('release') }, scope() {},
  }
  const model = { async close() { calls.push('model') } }
  const noop = () => undefined
  await expect(releaseEffects({ release: noop }, leases as never, model as never,
    noop, noop, undefined, noop, noop)).rejects.toBeUndefined()
  expect(calls).toEqual(['1', '2', 'child', 'release', 'model'])
  expect(programs.closes.size).toBe(0)
  expect(programs.retained.size).toBe(0)
})
