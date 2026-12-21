import { expect, it } from 'vitest'
import { type ContentBlock, createTextMessage, ModelError } from '@alvin0/ai-agent-sdk-core'
import { openAiAdapter } from '../../../packages/provider-openai/src/index.ts'

it('resolves on first demand and dispatches the captured route once', async () => {
  const reads: string[] = []
  const requests: unknown[] = []
  const adapter = openAiAdapter({
    apiKey: 'offline',
    baseUrl: 'https://fixture.invalid',
    models: [{ id: 'fixture', contextWindow: 8192, maxTokens: 1024 }],
    fetch: async (_input, init) => {
      requests.push(JSON.parse(String(init?.body)))
      return new Response('', { status: 503 })
    },
  })
  const signal = new AbortController().signal
  const cursor = adapter.stream({
    get provider() { reads.push('provider'); return 'openai' },
    get model() { reads.push('model'); return 'fixture' },
    get signal() { reads.push('signal'); return signal },
    messages: [createTextMessage('hello')],
  })[Symbol.asyncIterator]()
  expect(reads).toEqual([])
  expect(requests).toEqual([])
  await expect(cursor.next()).rejects.toBeInstanceOf(ModelError)
  expect(new Set(reads)).toEqual(new Set(['provider', 'signal', 'model']))
  expect(requests).toEqual([expect.objectContaining({ model: 'fixture' })])
})

it('stops the modality scan at the first unsupported block', async () => {
  const adapter = openAiAdapter({
    apiKey: 'offline',
    baseUrl: 'https://fixture.invalid',
    models: [{ id: 'fixture', inputModalities: ['text'] }],
    fetch: async () => { throw new Error('unexpected dispatch') },
  })
  const reads: string[] = []
  const content: ContentBlock[] = [{
    get type(): 'image' { reads.push('type'); return 'image' },
    get source(): never { throw new Error('unexpected source read') },
  }]
  Object.defineProperty(content, 1, { get() { reads.push('second'); throw new Error('unexpected block') } })
  const cursor = adapter.stream({
    provider: 'openai',
    model: 'fixture',
    messages: [{ ...createTextMessage('hello'), content }],
  })[Symbol.asyncIterator]()
  await expect(cursor.next()).rejects.toMatchObject({ code: 'UNSUPPORTED_CONTENT' })
  expect(reads).toEqual(['type'])
})
