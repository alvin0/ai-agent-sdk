import { agentPolicy } from '../../packages/core/src/internal/rust-host/agent-policy.ts'
import { expect, it, vi } from 'vitest'
import { AgentTeam } from '../../packages/core/src/agent/team/team.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import { captureManaged, openManaged } from '../../packages/core/src/internal/rust-host/run-team-admission.ts'
import { teamObservers } from '../../packages/core/src/internal/rust-host/run-team-observers.ts'
import { managedSessionCatalog } from '../../packages/core/src/internal/rust-host/run-team-catalog.ts'
import { attachTeamCatalog, workerGuards, overlayFacts } from './helpers/team-setup-ops.ts'
import { fixture } from './helpers/team-batch-fixture.ts'
import { progressView, rejectedSpawnView, terminalView }
  from '../../packages/core/src/internal/rust-host/run-team-views.ts'

it('joins the common hooks before the lead hooks and keeps their identities', () => {
  const run = [vi.fn(), vi.fn(), vi.fn()] as const
  const [common, first, second] = run.map(handler => ({ SessionStart: [{ handler }] }))
  const { team } = fixture({ lifecycleHooks: common,
    leadSessionOptions: { compaction: false, lifecycleHooks: [first, second] } } as never)
  // A session keeps its own copy of the lists, with the caller's functions.
  const hooks = team.lead.options.lifecycleHooks as unknown as readonly NonNullable<typeof common>[]
  expect(hooks.map(source => source.SessionStart[0]?.handler)).toEqual(run)
  expect(fixture({ leadSessionOptions: { compaction: false } }).team.lead.options.lifecycleHooks).toBeUndefined()
})

it('captures the observers of a team once', async () => {
  const log: string[] = []
  const common = {}
  const raw = {
    registry: new ModelRegistry(), lead: { id: 'lead', mode: 'basic' },
    get lifecycleHooks() { log.push('hooks'); return common },
    get onWorkerEvent() { log.push('callback'); return () => { log.push('worker') } },
  }
  const { options } = captureManaged(raw as never)
  const delivery = { agentObserver(name: string) { log.push(name) } }
  const binding = openManaged(options, delivery, undefined, undefined, AgentTeam.prototype, true)
  const { reportWorker, reportWake, wakeInvocation } = teamObservers(delivery, options, binding.observerTimeoutMs)
  const { signal } = new AbortController()
  const wake = wakeInvocation('lead', signal)
  expect(wake.signal).toBe(signal)
  await reportWorker!('member', {} as never)
  await reportWake!('member', {} as never)
  await wake.onEvent!({} as never)
  expect(log).toEqual(['hooks', 'callback', 'worker', 'member', 'lead'])
})

it('reads lead guard handles and foreground hook flags on every computation', () => {
  const reads: string[] = []
  const list = [{}], policy = {}
  const worker = {
    get lifecycleHooks() { reads.push('worker hooks'); return [] },
    get interceptors() { reads.push('worker interceptors'); return list },
    get approvals() { reads.push('worker approvals'); return policy },
  }
  const lead = {
    get lifecycleHooks() {
      reads.push('lead hooks')
      return { start: [{ get async() { reads.push('async'); return false } }] }
    },
    get interceptors() { reads.push('lead interceptors'); return list },
    get approvals() { reads.push('lead approvals'); return policy },
  }
  const resolve = workerGuards(lead as never, undefined)
  expect(resolve(worker as never)).toEqual({
    approvals: false, interceptors: false, unsharedHooks: ['start'],
  })
  expect(reads).toEqual(['worker hooks', 'lead hooks', 'async', 'lead interceptors', 'lead approvals',
    'worker interceptors', 'worker approvals'])
  const def = { id: 'a', get tools() { reads.push('tools'); return [] } }
  const config = { get compaction() { reads.push('compaction'); return undefined } }
  const facts = overlayFacts('template', false, def as never, config as never)
  expect(agentPolicy('teamPortWorkerOverlay', facts)).toMatchObject({
    omit: ['experimentalCodeMode', 'skillIds'], identity: 'member', definition: 'strip',
  })
  expect(reads.slice(7)).toEqual(['compaction', 'tools'])
  resolve(undefined)
  expect(reads.slice(9)).toEqual(['lead hooks', 'async', 'lead interceptors', 'lead approvals'])
})

it('binds catalog handlers and snapshots request descriptors without replaying getters', async () => {
  const owner = {} as Parameters<typeof attachTeamCatalog>[0]
  const log: string[] = []
  const app = {
    get experimentalForRequest() { log.push('request'); return () => undefined },
    names() { log.push('names'); return ['visible', 'hidden'] },
    schemas() { log.push('schemas'); return [{ get name() { log.push('name'); return 'visible' } }] },
  }
  const progress = { parse: vi.fn(), execute: vi.fn() }
  const schema = { name: 'progress', description: 'status', parameters: {} }
  const execute = vi.fn()
  attachTeamCatalog(owner, () => JSON.stringify([
    { tool: 'progress', schema, handler: 'progress' },
    { tool: 'wait', schema: { ...schema, name: 'wait' }, handler: 'control', concurrent: true },
  ]), execute, ['visible'], progress)
  const catalog = managedSessionCatalog(owner, app as never)!.experimentalForRequest!(new AbortController().signal)
  expect(catalog.names()).toEqual(['visible', 'progress', 'wait'])
  expect(catalog.schemas()).toBe(catalog.schemas())
  expect(log).toEqual(['request', 'names', 'schemas', 'name'])
  expect(catalog.get('progress')!.execute).toBe(progress.execute)
  const signal = new AbortController().signal
  await catalog.get('wait')!.execute({}, { get signal() { log.push('signal'); return signal } } as never)
  expect(execute).toHaveBeenCalledWith('wait', {}, signal)
  expect(log.slice(4)).toEqual(['signal'])
})

it('hydrates absolute progress and a single detached rejection with one request read', () => {
  const state = progressView('{"active":true,"nextAtMs":1234.75}')
  expect(state.nextAt).toBe('1970-01-01T00:00:01.234Z')
  const packet = terminalView('{}\n{}\n[]\n[]\nnull\n{}\n[{"name":"kept"}]\n{"sequence":3}')
  expect(packet.workers).toBe('[{"name":"kept"}]')
  const stamp = { at: 'now', monotonicMs: 1 } as never
  const read = vi.fn(() => 'a'.repeat(129))
  const view = rejectedSpawnView(packet.rejection!, { get name() { return read() } }, stamp, stamp)
  expect(view.event.member).toBe('a'.repeat(128))
  expect(view.next).toBe(4)
  expect(read).toHaveBeenCalledOnce()
})

it('keeps request controls across live refresh and reads the source method with its receiver', () => {
  const owner = {} as Parameters<typeof attachTeamCatalog>[0]
  const reads: string[] = []
  let name = 'one'
  attachTeamCatalog(owner, () => {
    reads.push(name)
    return JSON.stringify([{ tool: 'wait', handler: 'control', schema: { name, parameters: {} } }])
  }, vi.fn())
  const signal = new AbortController().signal
  const app = {
    get experimentalForRequest() {
      reads.push('get')
      return function (this: unknown, current: AbortSignal) {
        expect(this).toBe(app)
        expect(current).toBe(signal)
        reads.push('call')
        return app
      }
    },
    names: () => [], schemas: () => [], has: () => false, get: () => undefined,
  }
  const live = managedSessionCatalog(owner, app as never)!
  const view = live.experimentalForRequest!(signal)
  name = 'two'
  expect(live.names()).toEqual(['two'])
  expect(view.names()).toEqual(['one'])
  expect(view.has('one')).toBe(true)
  expect(view.get('two')).toBeUndefined()
  expect(reads).toEqual(['one', 'get', 'call', 'two'])
})

it('finishes hook comparison after the worker guard getters and preserves their exceptions', () => {
  const reads: string[] = []
  const failure = new Error('approval getter')
  const leadHooks = [ { start: [{ async: false }] } ]
  const mapped = vi.spyOn(leadHooks, "map").mockImplementation(callback => {
    const captured = Array.prototype.map.call(leadHooks, callback)
    return new Proxy(captured, { get(target, key, receiver) {
      if (key === "map") reads.push("shared")
      return Reflect.get(target, key, receiver)
    } })
  })
  const resolve = workerGuards({ lifecycleHooks: leadHooks } as never, undefined)
  try {
    expect(() => resolve({ get approvals() { reads.push('throw'); throw failure } } as never)).toThrow(failure)
    expect(reads).toEqual(['throw'])
    expect(resolve({ get approvals() { reads.push('read'); return undefined } } as never).unsharedHooks)
      .toEqual(['start'])
    expect(reads).toEqual(['throw', 'read', 'shared'])
  } finally {
    mapped.mockRestore()
  }
})
