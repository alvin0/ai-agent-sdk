import { expect, it } from 'vitest'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'

function prepared(trace: string[]) {
  const frames = ['A', 'B', 'C'].map(content => ({ choices: [{ index: 0, delta: { content } }] }))
  const bytes = new TextEncoder().encode(frames.map(frame => `data: ${JSON.stringify(frame)}\n\n`).join(''))
  const adapter = openAiAdapter({
    apiKey: 'offline', api: 'chat-completions', baseUrl: 'https://test.invalid/v1',
    fetch: async () => {
      const body = new ReadableStream<Uint8Array>({
        start(controller) {
          trace.push('enqueue')
          controller.enqueue(bytes)
        },
        cancel() { trace.push('cancel') },
      }, { highWaterMark: 0 })
      return new Response(body, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  return adapter.stream({ provider: 'openai', model: 'gpt-6-luna', messages: [] })[Symbol.asyncIterator]()
}

it('return after one public item discards the rest of a network packet and cancels the reader', async () => {
  const trace: string[] = []
  const stream = prepared(trace)
  const first = await stream.next()
  expect(first).toMatchObject({ done: false, value: { type: 'block-start' } })
  expect(trace).toEqual(['enqueue'])
  expect(await stream.return!()).toMatchObject({ done: true })
  expect(await stream.next()).toMatchObject({ done: true })
  expect(trace).toEqual(['enqueue', 'cancel'])
})

it('suspends between buffered deltas and preserves the order of concurrent pulls and return', async () => {
  const trace: string[] = []
  const stream = prepared(trace)
  await stream.next()
  const read = () => stream.next().then(row => {
    if (!row.done && row.value.type === 'text-delta') trace.push(row.value.text)
  })
  const a = read()
  const b = read()
  const closing = stream.return!()
  expect(trace).toEqual(['enqueue'])
  await Promise.all([a, b, closing])
  expect(trace).toEqual(['enqueue', 'A', 'B', 'cancel'])
  expect(await stream.next()).toMatchObject({ done: true })
})
