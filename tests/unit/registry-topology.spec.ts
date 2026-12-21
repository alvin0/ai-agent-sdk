import { expect, it } from 'vitest'
import { ModelAdapter, ModelRegistry, type StreamChunk } from '@alvin0/ai-agent-sdk-core'

class Adapter extends ModelAdapter {
  override providerInfo(provider: string) { return { id: provider, name: 'Fake' } }

  async *stream(): AsyncGenerator<StreamChunk> {
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

it('preserves reentrant adapter callbacks, overwrite order and direct-handle ownership', () => {
  const registry = new ModelRegistry()
  const observed: string[][] = []
  let nested: ReturnType<ModelRegistry['registerAdapter']> | undefined
  const inner = new Adapter()
  class ReentrantAdapter extends Adapter {
    override providerInfo(provider: string) {
      nested = registry.registerAdapter([provider, 'nested-only'], inner)
      return { id: provider, name: 'Outer' }
    }
  }
  registry.onAdaptersUpdated(() => {
    observed.push(registry.listProviders().map(entry => entry.name))
  })
  registry.registerAdapter(['shared'], new ReentrantAdapter())
  expect(registry.listProviders()).toEqual([
    { id: 'shared', name: 'Outer' }, { id: 'nested-only', name: 'Fake' },
  ])
  nested?.()
  expect(observed).toEqual([['Fake', 'Fake'], ['Outer', 'Fake'], []])
})

it('keeps a reentrant replacement when an older plugin disposes', () => {
  const registry = new ModelRegistry()
  const inner = new Adapter()
  let nested: ReturnType<ModelRegistry['registerAdapter']> | undefined
  let sharedCalls = 0
  class ReentrantAdapter extends Adapter {
    override providerInfo(provider: string) {
      if (provider === 'shared' && ++sharedCalls === 2) {
        nested = registry.registerAdapter(['shared'], inner)
      }
      return { id: provider, name: 'Plugin' }
    }
  }
  const dispose = registry.install({
    id: 'reentrant', displayName: 'Reentrant',
    setup(registrar) { registrar.registerAdapter(['shared', 'alias'], new ReentrantAdapter()) },
  })
  expect(sharedCalls).toBe(2)
  expect(registry.listProviders()).toEqual([
    { id: 'shared', name: 'Plugin' }, { id: 'alias', name: 'Plugin' },
  ])
  nested?.replace(['new', 'shared'])
  dispose()
  expect(registry.listProviders()).toEqual([{ id: 'new', name: 'Fake' }, { id: 'shared', name: 'Fake' }])
  nested?.()
  expect(registry.listProviders()).toEqual([])
})

it('uses the raw key captured from an adapter getter and preserves distinct UTF-16 routes', () => {
  const registry = new ModelRegistry()
  const captured = Symbol('route') as unknown as string
  let idReads = 0
  class GetterAdapter extends Adapter {
    override providerInfo(provider: string) {
      return { get id() { return ++idReads <= 2 ? provider : captured }, name: 'Getter' }
    }
  }
  const getter = registry.registerAdapter(['initial'], new GetterAdapter())
  const surrogate = registry.registerAdapter(['\ud800', '\ufffd'], new Adapter())
  expect(idReads).toBe(3)
  expect(registry.listProviders().map(entry => entry.id)).toEqual([captured, '\ud800', '\ufffd'])
  expect(registry.retryPolicy(captured)).toBeDefined()
  getter()
  surrogate()
  expect(registry.listProviders()).toEqual([])
})

it('admits candidate occurrences between iterator steps and adapter callbacks', () => {
  const registry = new ModelRegistry()
  const order: string[] = []
  const routes = ['shared', 'shared']
  routes[Symbol.iterator] = function* () {
    order.push('first')
    yield 'shared'
    order.push('second')
    yield 'shared'
    return undefined
  }
  class CallbackAdapter extends Adapter {
    override providerInfo(provider: string) {
      order.push('info:' + provider)
      registry.registerAdapter(['nested'], new Adapter())
      return { id: provider, name: 'Outer' }
    }
  }
  expect(() => registry.registerAdapter(routes, new CallbackAdapter()))
    .toThrow('an adapter for provider route "shared" is already registered')
  expect(order).toEqual(['first', 'info:shared', 'second'])
  expect(registry.listProviders()).toEqual([{ id: 'nested', name: 'Fake' }])
})

it('keeps escaped, well-formed and lone-surrogate routes distinct across replacement', () => {
  const registry = new ModelRegistry()
  const names = ['\0#1', '\0' + JSON.stringify('\ud800'), '\ud800', '\udc00', '\ud800\udc00', '\ufffd']
  const release = registry.registerAdapter(names, new Adapter())
  expect(registry.listProviders().map(row => row.id)).toEqual(names)
  for (const name of names) expect(registry.retryPolicy(name)).toBeDefined()
  release.replace([...names].reverse())
  expect(registry.listProviders().map(row => row.id)).toEqual([...names].reverse())
  release()
  expect(registry.listProviders()).toEqual([])
})
