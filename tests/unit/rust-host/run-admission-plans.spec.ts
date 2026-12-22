import { admitEntry } from "../../../packages/core/src/internal/rust-host/run-program-capabilities.ts"
import { openEffects } from './effect-fixture.ts'
import * as registryPorts from '../../../packages/core/src/internal/rust-host/run-engine-registry.ts'
import { teamObservers } from "../../../packages/core/src/internal/rust-host/run-team-observers.ts"
import { expect, it, vi } from 'vitest'
import {
  captureStreamEntry, captureSurfaceEntry, captureTurnEntry,
} from '../../../packages/core/src/internal/rust-host/run-entry.ts'
import { sessionProfile } from '../../../packages/core/src/internal/rust-host/session-bindings.ts'
import { ToolRegistry } from '../../../packages/core/src/agent/tool/registry.ts'

import { ModelRegistry } from '../../../packages/core/src/runtime/registry.ts'
import { AgentTeam } from '../../../packages/core/src/agent/team/team.ts'
import { openManaged, captureManaged } from '../../../packages/core/src/internal/rust-host/run-team-admission.ts'

it('admits all worker configurations from one managed snapshot', () => {
  type Options = Parameters<typeof captureManaged>[0]
  for (let flags = 0; flags < 256; ++flags) {
    const enabled = (bit: number) => (flags & (1 << bit)) !== 0
    const factory = enabled(0)
    const trace: PropertyKey[] = []
    const options = new Proxy({
      workerFactory: factory ? () => ({}) : undefined,
      inheritLeadTools: !enabled(1),
      workerTemplate: enabled(2) ? {} : undefined,
      workerSessionOptions: enabled(3) ? {
        tools: enabled(4) ? [] : undefined, skills: enabled(5) ? [] : undefined,
      } : undefined,
      leadSessionOptions: enabled(6) ? {} : undefined,
      lifecycleHooks: enabled(7) ? {} : undefined,
    } as unknown as Options, {
      get(target, key, receiver) {
        trace.push(key)
        return Reflect.get(target, key, receiver)
      },
    })
    const stripInherited = options.inheritLeadTools === false && options.workerTemplate === undefined
    const workerUsesLeadTools = !stripInherited && !factory && options.workerTemplate === undefined &&
      options.workerSessionOptions?.tools === undefined && options.workerSessionOptions?.skills === undefined
    const create = !(factory || (options.workerTemplate === undefined && options.workerSessionOptions === undefined &&
      options.leadSessionOptions === undefined && options.lifecycleHooks === undefined && !stripInherited))
    trace.length = 0
    expect(captureManaged(options).admission).toMatchObject({ hasSetup: factory, stripInherited, workerUsesLeadTools, create })
    expect(trace).toHaveLength(Object.keys(options).length)
    expect(new Set(trace).size).toBe(trace.length)
  }
})

it('uses the captured workerTemplate even when a second read would change it', () => {
  let index = 0
  const template = {}
  const options = { get workerTemplate() { return ++index === 1 ? template : undefined }, inheritLeadTools: false }
  const entry = captureManaged(options as unknown as Parameters<typeof captureManaged>[0])
  expect(entry.options.workerTemplate).toBe(template)
  expect(entry.admission).toMatchObject({
    hasSetup: false, stripInherited: false, workerUsesLeadTools: false, create: true,
  })
  expect(index).toBe(1)
})

it('rejects invalid queue sizes without coercion and selects the default at both endpoints', () => {
  const registry = new ModelRegistry()
  const teamCloseDefault = (maxQueued: unknown) => openManaged({
    registry, maxQueued, lead: { id: 'lead', mode: 'basic' },
  } as Parameters<typeof openManaged>[0], {}, undefined, undefined, AgentTeam.prototype, true).closeTimeoutMs
  for (const n of [0, 1024, undefined]) expect(teamCloseDefault(n)).toBe(30_000)
  for (const n of [-1, 1025, 0.5, NaN, Infinity, 1n, null, '1', { valueOf() { throw Error() } }]) {
    expect(() => teamCloseDefault(n)).toThrow('maxQueued')
  }
})

it('pins catalog and budget choices to a session options snapshot', () => {
  let tools = false
  const options = {
    get experimentalCodeMode() { return tools },
    tools: [],
  }
  const owner = {
    options, runtimeLimits: {},
    definition: {
      mode: 'basic', id: 'profile', instructions: '', skills: [], nativeTools: [],
      maxTurns: 3, maxToolCalls: 'auto', compaction: false,
    },
  }
  const profile = () => sessionProfile(owner as unknown as Parameters<typeof sessionProfile>[0])
  const snapshot = profile()
  expect(snapshot).toMatchObject({ catalog: 'extended', refresh: 'forced' })
  tools = true
  expect(profile()).toBe(snapshot)
  owner.options = { ...options }
  expect(profile()).toMatchObject({ catalog: 'effective', refresh: 'forced' })
})

it('stops capturing options at the first decisive getter', () => {
  const unexpected = (): never => { throw Error('unexpected property read') }
  const owner = { definition: { experimentalCodeMode: {} }, get options() { return unexpected() } }
  expect(captureStreamEntry(true, owner as unknown as Parameters<typeof captureStreamEntry>[1], false, true))
    .toEqual({ independent: true, seal: false, track: false })
  // Summary routing now consumes captured data in Rust. The switched-provider
  // callback contract is covered in compaction-owned.spec.ts.
  // Model getter short circuits are checked through dispatch for all 32 cases below.
})

it('distinguishes local catalogs, managed controls, observer order and overridden methods', () => {
  const options = { tools: Object.create(ToolRegistry.prototype) } as Parameters<typeof captureTurnEntry>[0]
  expect(captureTurnEntry(options, false, false)).toEqual({ dynamic: false, inlineAgent: false })
  expect(captureTurnEntry(options, true, true)).toEqual({ dynamic: true, inlineAgent: true })
  expect(captureSurfaceEntry('deep-human-in-loop', true)).toEqual({ check: true, ask: true, interactive: true })
  // Logger, observer and batching are checked through the live effect lease below.
})

it('delivers worker-only and combined observers once and captures the invocation callback', async () => {
  for (const team of [false, true]) for (const worker of [false, true]) {
    const calls: string[] = []
    const options = {
      registry: new ModelRegistry(), lead: { id: 'lead', mode: 'basic' },
      ...(worker ? { onWorkerEvent() { calls.push('local worker') } } : {}),
    } as unknown as Parameters<typeof openManaged>[0]
    const delivery = team ? { agentObserver(name: string) { calls.push('team ' + name) } } : {}
    const { observers } = openManaged(options, delivery, undefined, undefined, AgentTeam.prototype, true)
    const { reportWorker, leadInvocation } = teamObservers(delivery, options, observers)
    const event = {} as Parameters<NonNullable<typeof reportWorker>>[1]
    let reads = 0
    const invocation = leadInvocation('lead', {
      get onEvent() {
        if (++reads > 1) throw Error('observer read twice')
        return () => { calls.push('local lead') }
      },
    })
    await reportWorker?.('worker', event)
    await invocation?.onEvent?.(event)
    expect(reads).toBe(1)
    expect(calls).toEqual([
      ...(worker ? ['local worker'] : []),
      ...(team ? ['team worker', 'team lead'] : []),
      'local lead',
    ])
  }
})

it("resolves execution limits on the existing turn receipt", () => {
  const base = admitEntry({}, "Turn").plan.execution
  expect(base).toMatchObject({
    config: { maxParallel: 8, maxToolResultBytes: 4194304, useToolScheduler: true },
    measure: false, report: false, exact: false, requestBytes: 33554432,
  })
  expect(base.config).not.toHaveProperty("maxTurns")
  const { execution } = admitEntry({
    bounds: { maxSteps: 4, maxParallel: 2, maxToolResultBytes: 900, maxTotalTokens: 600, maxTurnDurationMs: 100 },
    modelTimeoutMs: 250, maxModelRequestBytes: 200, maxModelResponseBytes: 400,
  }, "Turn").plan
  expect(execution).toMatchObject({
    config: { maxTurns: 4, maxParallel: 2, maxToolResultBytes: 900, maxTotalTokens: 600, maxTurnDurationMs: 100 },
    measure: true, report: true, exact: true, requestBytes: 200, deadlines: { totalMs: 250 },
  })
})

it('opens an inline turn from the captured prompt, limits and callback identity', () => {
  const reads: string[] = []
  const { plan } = admitEntry({
    get system() { reads.push('system'); return 'prompt' },
    get bounds() { reads.push('bounds'); return { maxSteps: 3, repeatToolLimit: 'auto', maxToolResultTokens: 100 } },
    get toolErrorRendering() { reads.push('render'); return () => 'render' },
    commentary: 'off',
  }, 'Agent')
  expect(reads).toEqual(['system', 'bounds', 'render'])
  expect(plan.execution.config).toMatchObject({
    maxTurns: 3, maxToolResultTokens: 100, legacyToolErrors: true, customToolErrors: true, guardLimits: {},
  })
  expect(plan.execution.config).not.toHaveProperty('guardLimits.repeats')
  expect(plan.system).toMatch(/^prompt\n\n/)
  expect(plan.system).toContain('Do not emit progress commentary')
  expect(plan.forcedSystem).toBe(plan.system + '\n\n' + admitEntry({ bounds: { maxSteps: 3 } }, 'Turn').plan.forcedSystem)
})

it('publishes reminder values rather than the snapshot reference for both entry points', () => {
  for (const purpose of ['Turn', 'Agent'] as const) {
    const reads: number[] = []
    const thresholds = [7, 2]
    Object.defineProperty(thresholds, 0, { get() { reads.push(0); return 7 }, enumerable: true })
    const { plan } = admitEntry({ bounds: { maxToolCalls: 12, toolBudgetRemindAt: thresholds } }, purpose)
    expect(plan.execution.config).toMatchObject({ toolBudgetRemindAt: [7, 2] })
    expect(reads).toEqual([0])
  }
})

it('preserves model routes and context getter order for every combination of capabilities', async () => {
  const lookup = vi.spyOn(registryPorts, 'runEngineAdapter')
  const transportLookup = vi.spyOn(registryPorts, 'transportRegistration')
  try {
    for (let mask = 0; mask < 32; mask++) {
      const direct = !!(mask & 1), adapter = !!(mask & 2), transport = !!(mask & 4)
      const observed = !!(mask & 8), scoped = !!(mask & 16)
      const registry = new ModelRegistry()
      const reads: string[] = []
      const marker = new Error('selected')
      const stop = () => { throw marker }
      vi.spyOn(registry, 'stream').mockImplementation(stop)
      lookup.mockReturnValue(adapter ? { stream: stop } as never : undefined)
      transportLookup.mockClear().mockImplementation(stop)
      const { effects, model } = openEffects(registry, {}, undefined, direct ? {} as never : undefined)
      Object.defineProperties(model.invocationContextForProvider()!, {
        observation: { get() { reads.push('observation'); return observed ? {} : undefined } },
        scope: { get() { reads.push('scope'); return scoped ? {} : undefined } },
      })
      try {
        const pull = model.dispatch(1, { provider: 'offline', model: 'gpt-6-luna', messages: [] },
          undefined, transport ? 'adapterOrTransport' : 'adapter')
        expect(direct && adapter).toBe(true)
        await pull
      } catch (error) { expect(error).toBe(marker) }
      const eligible = direct && !adapter && transport
      expect(transportLookup).toHaveBeenCalledTimes(eligible && !observed && !scoped ? 1 : 0)
      expect(registry.stream).toHaveBeenCalledTimes((direct && adapter) || (eligible && !observed && !scoped) ? 0 : 1)
      expect(reads).toEqual(!eligible ? [] : observed ? ['observation'] : ['observation', 'scope'])
      await effects.close()
    }
  } finally {
    lookup.mockRestore()
    transportLookup.mockRestore()
  }
})

it('keeps effect ownership, batching and reporting identical across reachable capabilities', async () => {
  for (let mask = 0; mask < 128; mask++) {
    const direct = !!(mask & 1), accounting = !!(mask & 2), observer = !!(mask & 4)
    const logger = !!(mask & 8), exact = !!(mask & 16), events = !!(mask & 32), work = !!(mask & 64)
    const log = vi.fn()
    const context = {}
    const { effects, model, state } = openEffects(undefined, context, accounting ? vi.fn() as never : undefined,
      direct ? { observation: observer ? {} : undefined, logger: logger ? log : undefined,
        exactStreamLimit: exact, publishEvents: events, workTime: work } as never : undefined)
    expect(model.invocationContextForProvider() !== context).toBe(direct && !accounting)
    expect(log).toHaveBeenCalledTimes(direct && !observer && logger ? 1 : 0)
    expect(state.pullBatch).toBe(direct && exact ? 1 : 32)
    expect(state.pullProgress).toBe(direct && events ? 4 : false)
    expect(!!state.work).toBe(direct && work)
    expect(!!effects.observer).toBe(direct && observer)
    await effects.close()
  }
})

it('rechecks live adapter methods in selector order and stops at the first override', async () => {
  const { ModelAdapter } = await import('../../../packages/core/src/contract/adapter.ts')
  class Fixture extends ModelAdapter {
    override async *stream(): AsyncGenerator<never> {}
  }
  const registry = new ModelRegistry()
  const adapter = new Fixture()
  registry.registerAdapter(['fixture'], adapter)
  expect(registryPorts.runEngineAdapter(registry, 'fixture')).toBe(adapter)
  const reads: string[] = []
  Object.defineProperties(adapter, {
    prepareCall: { get() { reads.push('prepare'); return ModelAdapter.prototype.prepareCall } },
    resolveModel: { get() { reads.push('resolve'); return undefined } },
    providerInfo: { get() { throw new Error('unexpected read') } },
  })
  expect(registryPorts.runEngineAdapter(registry, 'fixture')).toBeUndefined()
  expect(reads).toEqual(['prepare', 'resolve'])
})
