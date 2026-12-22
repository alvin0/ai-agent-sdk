import { expect, it, vi } from 'vitest'
import { ModelAdapter, ModelError, type StreamChunk } from '../../packages/core/src/index.ts'
import { RegistryRoutes } from '../../packages/core/src/runtime/registry-routes.ts'
import { streamAdapter, type RuntimeAdapterRegistration } from '../../packages/core/src/runtime/model-stream.ts'
import { ModelRegistry } from '../../packages/core/src/runtime/registry.ts'
import { runEngineAdapter, transportRegistration } from '../../packages/core/src/internal/rust-host/run-engine-registry.ts'
import { requireRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import topology from '../fixtures/parity/runtime/registry-routes-glue.json'
import streams from '../fixtures/parity/runtime/raw-stream-glue.json'

it('replays route replacement, conflicts, unsubscribe and disposal recorded from TypeScript', () => {
  const routes = new RegistryRoutes()
  const observations: string[][] = []
  const release = routes.onAdaptersUpdated(() => observations.push(routes.listProviders().map(row => row.id)))
  class Adapter extends ModelAdapter {
    override providerInfo(id: string) { return { id, name: id.toUpperCase() } }
    async *stream(): AsyncGenerator<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
  }
  const adapter = new Adapter()
  const registration = routes.registerAdapter(['a', 'b'], adapter)
  expect(() => routes.registerAdapter(['c', 'a'], adapter)).toThrow(expect.objectContaining(topology.conflict))
  registration.replace(['b', 'c'])
  release()
  registration()
  expect(() => registration.replace(['d'])).toThrow(expect.objectContaining(topology.disposed))
  expect({ observations, providers: routes.listProviders() }).toEqual({
    observations: topology.observations, providers: topology.providers,
  })
})

it.each(streams)('replays the registered model adapter $mode path recorded from TypeScript', async expected => {
  const order: string[] = []
  const events: StreamChunk[] = []
  const controller = new AbortController()
  if (expected.mode === 'abort') controller.abort(new ModelError('stopped', 'ABORTED'))
  const adapter = {} as ModelAdapter
  const registration = { adapter } as RuntimeAdapterRegistration
  const options = { provider: 'route', model: 'sample', messages: [], signal: controller.signal }
  const iterator = streamAdapter({
    options, context: {}, onDispatch() { order.push('dispatch') }, prepared: {
      registration, config: options, modelInfo: { provider: 'route', id: 'sample', name: 'Sample' }, dispatch() {
        order.push('open')
        return (async function* (): AsyncGenerator<StreamChunk> {
          try {
            order.push('next')
            yield { type: 'text-delta', index: 0, text: 'fixture' }
            order.push('next')
            if (expected.mode === 'failure') throw new ModelError('offline', 'SERVER')
            yield { type: 'finish', reason: { kind: 'stop' } }
          } finally { order.push('close') }
        })()
      },
    },
    maxCatalogBytes: 10000, defaults: {}, registration: () => registration, registeredAdapter: () => adapter,
  })
  for await (const event of iterator) {
    events.push(event)
    if (expected.mode === 'return') break
  }
  expect({ order, events }).toEqual({ order: expected.order, events: expected.events })
})

it('keeps a single typed route lookup live across replacement and middleware changes', () => {
  class Adapter extends ModelAdapter {
    async *stream(): AsyncGenerator<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
  }
  const registry = new ModelRegistry()
  const first = new Adapter()
  const second = new Adapter()
  const route = 'surrogate-\uD800'
  const replacement = 'surrogate-\uFFFD'
  const release = registry.registerAdapter([route], first)
  registry.registerAdapter([replacement], second)
  const core = vi.spyOn(requireRustRuntime(), 'coreJsGlue')
  const binding = requireRustRuntime() as unknown as {
    NamedRegistryRoutes: { prototype: { get(route: string): number } }
  }
  const lookup = vi.spyOn(binding.NamedRegistryRoutes.prototype, 'get')
  try {
    expect(runEngineAdapter(registry, route)).toBe(first)
    expect(runEngineAdapter(registry, replacement)).toBe(second)
    expect(lookup).toHaveBeenCalledTimes(2)
    expect(core).not.toHaveBeenCalled()
    const remove = registry.use((_options, next) => next())
    expect(runEngineAdapter(registry, route)).toBeUndefined()
    expect(lookup).toHaveBeenCalledTimes(2)
    remove()
    release.replace(['new-route'])
    expect(runEngineAdapter(registry, route)).toBeUndefined()
    expect(runEngineAdapter(registry, 'new-route')).toBe(first)
    expect(runEngineAdapter(registry, replacement)).toBe(second)
  } finally {
    core.mockRestore()
    lookup.mockRestore()
  }
})

it('preserves direct member labels when probing a registered transport', () => {
  const registry = new ModelRegistry()
  registry.registerAdapter(['probe'], new class extends ModelAdapter {
    async *stream(): AsyncGenerator<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
  }())
  const prototype = Object.getPrototypeOf
  const marker = Symbol.for
  let first: unknown, second: unknown
  try {
    Object.getPrototypeOf = 42 as never
    try { transportRegistration(registry, 'probe') } catch (error) { first = error }
    Object.getPrototypeOf = prototype
    Symbol.for = 42 as never
    try { transportRegistration(registry, 'probe') } catch (error) { second = error }
  } finally {
    Object.getPrototypeOf = prototype
    Symbol.for = marker
  }
  expect(first).toEqual(new TypeError('Object.getPrototypeOf is not a function'))
  expect(second).toEqual(new TypeError('Symbol.for is not a function'))
})
