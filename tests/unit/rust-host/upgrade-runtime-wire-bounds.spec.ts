import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createRuntimeHttpProvider, defineWireProtocol } from '@alvin0/ai-agent-sdk-provider-http'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'runtime_wire_bounds.json')

async function evaluate(body: Readonly<Record<string, unknown>>, maxRequestBytes: number, image = false) {
  let sends = 0
  const protocol = defineWireProtocol({
    id: 'bounded-echo', defaultDialect: {}, endpointPath: () => '/echo',
    serialize: () => body,
    async *translate(events) {
      for await (const event of events) {
        yield { type: 'text-delta', index: 0, text: String(event.data.length) }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    },
  })
  const adapter = createRuntimeHttpProvider({
    displayName: 'Bounded echo', baseUrl: 'https://example.invalid',
    auth: { kind: 'none' }, protocol, maxRequestBytes,
    fetch: async () => {
      sends++
      const data = 'data: ' + 'a'.repeat(1_048_577) + '\n\n'
      return new Response(data, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  try {
    const tools = image ? [{ type: 'native', name: 'image-generation' } as const] : []
    const stream = adapter.stream({ provider: 'bounded-echo', model: 'fixture', messages: [], tools })
    for await (const chunk of stream) {
      if (chunk.type === 'text-delta') return { sends, size: chunk.text }
    }
    throw new Error('missing payload')
  } catch (reason) {
    if (!(reason instanceof Error)) throw reason
    const code = Reflect.get(reason, 'code')
    if (!sends) return { sends, code, message: reason.message }
    return { sends, code }
  }
}

it('bounds runtime serializers before the request and gives image tools the larger SSE limit', async () => {
  let nested: Record<string, unknown> = {}
  for (let depth = 0; depth < 70; depth++) nested = { nested }
  const report = [
    await evaluate({ value: 'large' }, 8), await evaluate(nested, 4096),
    await evaluate({}, 8), await evaluate({}, 8, true),
  ]
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
