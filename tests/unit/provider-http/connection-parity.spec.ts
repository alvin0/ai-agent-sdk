import { readFileSync } from 'node:fs'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { expect, it } from 'vitest'
import { createHttpProvider } from '../../../packages/provider-http/src/configurable/http-provider.ts'

const recording = new URL('../../fixtures/parity/provider-http/connection.json', import.meta.url)

it('replays configured connection, cold catalog sharing, and prepared wire bytes', async () => {
  const trace: string[] = []
  const wire: unknown[] = []
  const route = createHttpProvider({
    displayName: 'Fixture', protocol: openAiResponsesProtocol,
    baseUrl: 'https://fixture.invalid/v1/',
    headers: ({ provider }) => { trace.push(`headers:${provider}`); return { 'x-layer': 'route' } },
    auth: [
      { kind: 'dynamic', resolve: (_signal, _context, provider) => {
        trace.push(`auth:${provider}`)
        return { authorization: 'Bearer fixture' }
      } },
      { kind: 'query', name: 'fixture_key', value: 'fixture-value' },
    ],
    discoverModels: async ({ provider }) => {
      trace.push(`discover:${provider}`)
      await new Promise(resolve => setTimeout(resolve, 10))
      return [{ id: 'gpt-6-luna', maxTokens: 32 }]
    },
    transformRequest: body => { trace.push('serialize'); return body },
    fetch: async (url, init) => {
      const headers = new Headers(init?.headers)
      wire.push([String(url), headers.get('authorization'), headers.get('x-layer'), init?.body])
      return new Response('data: {"type":"response.completed","response":{}}\n\n',
        { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const provider = 'fixture'
  const model = 'gpt-6-luna'
  const [first, second] = await Promise.all([route.prepareCall(provider, model), route.prepareCall(provider, model)])
  const chunks = []
  for (const prepared of [first, first, second]) {
    for await (const chunk of prepared.stream({ provider, model, messages: [] })) chunks.push(chunk)
  }
  const result = { trace, wire, chunks, models: [first.model, second.model] }
  expect(result).toEqual(JSON.parse(readFileSync(recording, 'utf8')))
})
