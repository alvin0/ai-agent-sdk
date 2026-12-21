import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import {
  ModelAdapter, ModelRegistry, type GenerateOptions, type ModelInvocationContext, type StreamChunk,
} from '@alvin0/ai-agent-sdk-core'

async function record() {
  const events: unknown[][] = []
  const registry = new ModelRegistry({ defaults: { contextWindow: 100 } })
  const signal = new AbortController().signal
  const marker = Object.freeze({ label: 'adapter lookup failed' })
  const context = { agentId: 'fixture-agent' }
  const request = { provider: 'route', model: 'sample', messages: [] }
  class Adapter extends ModelAdapter {
    constructor(readonly label: string) { super() }
    override async listModels(provider: string, caller?: AbortSignal) {
      events.push(['list', this.label, caller === signal])
      return [{ provider, id: 'sample', name: this.label }]
    }

    override async resolveModel(provider: string, model: string, caller?: AbortSignal) {
      events.push(['resolve', this.label, model, caller === signal])
      if (model === 'broken') throw marker
      return { provider, id: model, name: this.label, defaultMaxTokens: 25 }
    }

    override async *stream(options: GenerateOptions, invocation?: ModelInvocationContext): AsyncGenerator<StreamChunk> {
      events.push(['stream', this.label, options.maxTokens ?? null, invocation?.agentId ?? null])
      yield { type: 'text-delta', index: 0, text: this.label }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const unsubscribe = registry.onAdaptersUpdated(() => {
    events.push(['updated', ...registry.listProviders().map(provider => provider.id)])
  })
  const first = registry.registerAdapter(['route'], new Adapter('first'))
  const removeMiddleware = registry.use((options, next, invocation) => {
    events.push(['middleware', options.model, invocation.agentId ?? null])
    return next()
  })
  const listed = await registry.listModels('route', signal)
  const catalog = await registry.modelCatalog('route', { signal })
  const prepared = await registry.prepareCall(request, signal, context)
  let identity = false
  try { await registry.resolveModelInfo('route', 'broken', signal) } catch (error) { identity = error === marker }
  first()
  registry.registerAdapter(['route'], new Adapter('second'))
  const chunks = []
  for await (const chunk of prepared.stream({ ...request, ...prepared.config })) chunks.push(chunk)
  let secondDispatch: string | undefined
  try { prepared.stream({ ...request, ...prepared.config }) } catch (error) {
    secondDispatch = (error as { code: string }).code
  }
  unsubscribe()
  removeMiddleware()
  removeMiddleware()
  for await (const chunk of registry.stream(request)) chunks.push(chunk)
  return { events, listed, catalog: { models: catalog.models, state: catalog.state }, identity,
    prepared: { config: prepared.config, context: prepared.context, adapterDefaults: prepared.adapterDefaults,
      frozen: Object.isFrozen(prepared.config) && Object.isFrozen(prepared.model) }, chunks, secondDispatch }
}

it('replays TypeScript registry lookup, subscriptions, and prepared generation binding', async () => {
  const fixture = new URL('../fixtures/parity/runtime/model-registry-js-glue.json', import.meta.url)
  expect(await record()).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('validates live route metadata before committing and closes a failed replacement iterator', () => {
  const events: string[] = []
  const reason = Object.freeze({ source: 'metadata' })
  class Routes extends ModelAdapter {
    override providerInfo(route: string) {
      events.push(route)
      return {
        get id() { events.push('id'); return route },
        get name() {
          events.push('name')
          if (route === 'broken') throw reason
          return route
        },
      }
    }
    override providerRetryPolicy(route: string) {
      events.push('retry')
      return super.providerRetryPolicy(route)
    }
    override async *stream(): AsyncIterable<StreamChunk> {
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }
  const registry = new ModelRegistry()
  const release = registry.registerAdapter(['original'], new Routes())
  expect(events).toEqual(['original', 'id', 'id', 'name', 'name', 'id', 'name', 'retry'])
  events.length = 0
  function* replacement() {
    try {
      yield 'broken'
      yield 'unreachable'
    } finally {
      events.push('closed')
      throw new Error('iterator cleanup')
    }
  }
  let thrown: unknown
  try { release.replace(replacement() as unknown as string[]) } catch (error) { thrown = error }
  expect(thrown).toBe(reason)
  expect(events).toEqual(['broken', 'id', 'id', 'name', 'closed'])
  expect(registry.listProviders()).toEqual([{ id: 'original', name: 'original' }])
  release()
})
