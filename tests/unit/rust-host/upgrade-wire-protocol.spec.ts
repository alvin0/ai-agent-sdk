import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createTextMessage, ModelError } from '@alvin0/ai-agent-sdk-core'
import { createHttpProvider, type WireProtocol } from '@alvin0/ai-agent-sdk-provider-http'

const folder = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(folder, 'wire_protocol.json')

function protocol(log: unknown[]): WireProtocol<{ version: string }> {
  return {
    id: 'echo', defaultDialect: { version: '42' },
    endpointPath: () => '/echo',
    protocolHeaders: d => ({ 'x-echo': d.version }),
    serialize: request => ({ model: request.options.model, count: request.options.messages.length }),
    async *translate(stream) {
      let text = ''
      for await (const { event, data } of stream) {
        log.push({ event: event ?? null, data })
        if (event === 'completed') {
          yield { type: 'block-end', index: 0, block: { type: 'text', text } }
          yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 2, totalTokens: 3 } }
          yield { type: 'finish', reason: { kind: 'stop' } }
          return
        }
        text += data
        yield { type: 'text-delta', index: 0, text: data }
      }
      throw new ModelError('Missing echo completion', 'STREAM_CLOSED')
    },
  }
}

async function echo(frames: string) {
  const log: unknown[] = []
  const provider = createHttpProvider({
    displayName: 'Echo', protocol: protocol(log), baseUrl: 'https://fixture.invalid/v1', auth: { kind: 'none' },
    fetch: async (url, init) => {
      const headers = new Headers(init?.headers)
      log.push({
        path: new URL(String(url)).pathname, body: JSON.parse(String(init?.body)),
        accept: headers.get('accept'), version: headers.get('x-echo'),
      })
      return new Response(frames, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  try {
    const input = { provider: 'fixture', model: 'echo', messages: [createTextMessage('go')] }
    for await (const chunk of provider.stream(input)) log.push(chunk)
  } catch (error) {
    if (!(error instanceof ModelError)) throw error
    log.push({ code: error.code, message: error.message })
  }
  return log
}

it('runs a custom SSE protocol with a terminal frame, trailing events and premature EOF', async () => {
  const first = ': heartbeat\n\ndata: 🍎\n\nevent: more\ndata: !\n\n'
  const report = [await echo(first + 'event: completed\ndata: end\n\ndata: late\n\n'), await echo(first)]
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
