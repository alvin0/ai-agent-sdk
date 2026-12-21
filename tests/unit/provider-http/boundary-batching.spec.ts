import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { expect, it } from 'vitest'
import { snapshotJsonObject } from '../../../packages/provider-http/src/common/json-snapshot.ts'

it('keeps descriptor reads in depth-first order at the JSON node limit', () => {
  const reads: PropertyKey[] = []
  const track = <T extends object>(value: T) => new Proxy(value, {
    getOwnPropertyDescriptor(target, key) {
      reads.push(key)
      return Reflect.getOwnPropertyDescriptor(target, key)
    },
  })
  const value = track({
    first: track({ nested: 1 }),
    get blocked(): number { throw new Error('the getter must stay unread') },
    trailing: 3,
  })
  expect(() => snapshotJsonObject(value, {
    maxNodes: 3, maxDepth: 4, maxObjectFields: 8, maxArrayItems: 8, maxKeyBytes: 32, maxBytes: 1024,
  })).toThrow('JSON data must not use accessors')
  expect(reads).toEqual(['first', 'nested', 'blocked'])
})

it('aborts between chunks decoded from the same provider frame', async () => {
  const caller = new AbortController()
  let reads = 0
  let cancelled = false
  const frame = { choices: [{ index: 0, delta: { content: 'hello' } }] }
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      reads++
      if (reads === 1) controller.enqueue(new TextEncoder().encode(`data: ${JSON.stringify(frame)}\n\n`))
    },
    cancel() { cancelled = true },
  }, { highWaterMark: 0 })
  const adapter = openAiAdapter({
    api: 'chat-completions',
    apiKey: 'fixture',
    fetch: async () => new Response(body, { headers: { 'content-type': 'text/event-stream' } }),
  })
  const stream = adapter.stream({
    provider: 'openai', model: 'gpt-6-luna', messages: [], signal: caller.signal,
  })[Symbol.asyncIterator]()

  try {
    await expect(stream.next()).resolves.toMatchObject({ value: { type: 'block-start' }, done: false })
    expect(reads).toBe(1)
    caller.abort(new Error('stop after the first chunk'))
    await expect(stream.next()).rejects.toMatchObject({ code: 'ABORTED' })
    expect(reads).toBe(1)
    expect(cancelled).toBe(true)
  } finally {
    await stream.return?.()
  }
})
