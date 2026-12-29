import { expect, it } from 'vitest'
import { openAiAdapter } from '@alvin0/ai-agent-sdk-provider-openai'
import { frames, text } from './upgrade-stream-pipeline-fixture'

it('keeps credentials, headers, request bytes and partial SSE decoders local to each call', async () => {
  let keys = 0, headers = 0
  const requests: unknown[] = []
  const adapter = openAiAdapter({
    apiKey: () => 'key-' + ++keys,
    headers: () => ({ 'x-attempt': String(++headers) }),
    fetch: async (url, init) => {
      const h = new Headers(init?.headers)
      const body = JSON.parse(String(init?.body)) as { max_output_tokens: number }
      const n = body.max_output_tokens
      requests.push([String(url), h.get('authorization'), h.get('x-attempt'), n])
      const wire = frames('responses').join('').replaceAll('A', String(n))
      const bytes = new TextEncoder().encode(wire)
      const cut = bytes.indexOf(0xf0) + 1
      let first = true
      return new Response(new ReadableStream<Uint8Array>({
        pull(controller) {
          if (first) controller.enqueue(bytes.subarray(0, cut))
          else { controller.enqueue(bytes.subarray(cut)); controller.close() }
          first = false
        },
      }), { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  async function read(maxTokens: number) {
    let answer = ''
    for await (const item of adapter.stream({ provider: 'openai', model: 'fixture', messages: [], maxTokens })) {
      if (item.type === 'text-delta') answer += item.text
    }
    return answer
  }
  expect(await read(1)).toBe(text.replace('A', '1'))
  const pair = await Promise.all([read(2), read(3)])
  expect(pair).toEqual([text.replace('A', '2'), text.replace('A', '3')])
  expect([keys, headers]).toEqual([3, 3])
  expect(requests).toEqual([1, 2, 3].map(n =>
    ['https://api.openai.com/v1/responses', 'Bearer key-' + n, String(n), n]))
})
