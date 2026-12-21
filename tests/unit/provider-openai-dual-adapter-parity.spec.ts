import type { GenerateOptions, ModelAdapter, ModelCatalogOptions } from '@alvin0/ai-agent-sdk-core'
import { expect, it } from 'vitest'
import { OpenAiDualApiAdapter } from '../../packages/provider-openai/src/dual-api.ts'
import recording from '../fixtures/parity/provider-openai/dual-adapter.json' with { type: 'json' }

it('replays dual OpenAI adapter dispatch and catalog publication', async () => {
  const calls: unknown[][] = []
  const makeAdapter = (api: string, id: string) => ({
    listModels(provider: string) {
      calls.push(['list', api, provider, this === adapters[api]])
      return Promise.resolve([{ id }])
    },
    modelCatalog(provider: string, options: ModelCatalogOptions) {
      calls.push(['catalog', api, provider, options.refresh === 'force'])
      return Promise.resolve({ provider, revision: api, models: [{ id }] })
    },
    stream(options: { model: string }) {
      calls.push(['stream', api, options.model])
      return { [Symbol.asyncIterator]: async function* () {} }
    },
  })
  const adapters: Record<string, ReturnType<typeof makeAdapter>> = {
    responses: makeAdapter('responses', 'r'),
    'chat-completions': makeAdapter('chat-completions', 'c'),
  }
  const dual = new OpenAiDualApiAdapter(adapters.responses as unknown as ModelAdapter,
    adapters['chat-completions'] as unknown as ModelAdapter,
    new Map([['r', 'responses'], ['c', 'chat-completions']]), 'responses')
  const listed = await dual.listModels('fixture')
  const { observedAt, ...catalog } = await dual.modelCatalog('fixture', { refresh: 'force' })
  expect(Number.isFinite(Date.parse(observedAt))).toBe(true)
  dual.stream({ model: 'c' } as GenerateOptions)
  dual.stream({ model: 'unknown' } as GenerateOptions)
  expect({ calls, listed, catalog, listedFrozen: Object.isFrozen(listed),
    modelsFrozen: Object.isFrozen(catalog.models) }).toEqual(recording)
})
