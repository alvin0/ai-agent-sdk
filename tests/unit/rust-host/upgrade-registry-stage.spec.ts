import { expect, it } from 'vitest'
import { ModelAdapter, ModelRegistry, type ModelProviderPlugin, type ModelProviderRegistrar,
  type StreamChunk } from '@alvin0/ai-agent-sdk-core'

class Fixture extends ModelAdapter {
  async *stream(): AsyncIterable<StreamChunk> { yield { type: 'finish', reason: { kind: 'stop' } } }
}

it('reads provider identity lazily and never opens a duplicate plugin', () => {
  const registry = new ModelRegistry()
  const observed: string[] = []
  const plugin: ModelProviderPlugin = new Proxy({
    id: 'example', family: 'fixture', displayName: 'Fixture', setup() { observed.push('installed') },
  }, {
    get(target, key, receiver) {
      observed.push(String(key))
      return Reflect.get(target, key, receiver) as unknown
    },
  })
  registry.install(plugin)
  expect(observed).toEqual(['id', 'id', 'displayName', 'displayName', 'setup', 'family', 'setup', 'installed'])
  observed.length = 0
  expect(() => registry.install(plugin)).toThrow('plugin "example" is already installed')
  expect(observed).toEqual(['id', 'id'])
})

it('retains only live staged registrations and closes staging before notifying', () => {
  const registry = new ModelRegistry()
  const effects: string[] = []
  let saved: ModelProviderRegistrar
  registry.onAdaptersUpdated(() => effects.push(registry.listProviders().map(p => p.id).join(',')))
  const dispose = registry.install({
    id: 'fixture', displayName: 'Fixture',
    setup(registrar) {
      saved = registrar
      const adapter = new Fixture()
      const first = registrar.registerAdapter(['a'], adapter)
      const second = registrar.registerAdapter(['b'], adapter)
      first()
      second.replace(['a', 'c'])
      expect(() => first.replace(['d'])).toThrow('a disposed staged registration cannot replace routes')
      return () => effects.push('cleaned')
    },
  })
  expect(() => saved.registerAdapter(['d'], new Fixture())).toThrow('plugin "fixture" staging registrar is closed')
  dispose()
  dispose()
  expect(effects).toEqual(['a,c', '', 'cleaned'])
})

it('rolls back failed preparation and keeps both failures by identity in order', () => {
  const cause = new Error('preparation')
  const cleanup = new Error('cleanup')
  const registry = new ModelRegistry()
  let fail = false
  const adapter = new Fixture()
  const describe = adapter.providerInfo.bind(adapter)
  adapter.providerInfo = route => {
    if (fail) throw cause
    return describe(route)
  }
  let failure: unknown
  try {
    registry.install({ id: 'example', displayName: 'Example', setup(registrar) {
      registrar.registerAdapter(['route'], adapter)
      fail = true
      return () => { throw cleanup }
    } })
  } catch (error) { failure = error }
  expect(failure).toMatchObject({ code: 'PLUGIN_INSTALL_FAILED', message: 'plugin "example" commit validation failed' })
  const combined = (failure as Error).cause as AggregateError
  expect(combined.errors).toHaveLength(2)
  expect(combined.errors[0]).toBe(cause)
  expect(combined.errors[1]).toBe(cleanup)
  expect(registry.listProviders()).toEqual([])
})

it('settles rejected preparation on the original promise turn with the caller value', async () => {
  const registry = new ModelRegistry()
  const events: string[] = []
  const cause = Object.freeze({ rejected: true })
  const adapter = new Fixture()
  adapter.prepareCall = () => {
    events.push('prepare')
    return Promise.reject(cause)
  }
  registry.registerAdapter(['route'], adapter)
  const result = registry.prepareCall({ provider: 'route', model: 'gpt-6-luna' })
  events.push('return')
  let failure: unknown
  const seen = result.catch((error: unknown) => { events.push('rejected'); failure = error })
  await Promise.resolve()
  events.push('first')
  await Promise.resolve()
  events.push('second')
  await seen
  expect(failure).toBe(cause)
  expect(events).toEqual(['prepare', 'return', 'first', 'rejected', 'second'])
})
