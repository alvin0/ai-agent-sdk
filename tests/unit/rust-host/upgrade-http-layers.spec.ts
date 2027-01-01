import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createHttpProvider } from '@alvin0/ai-agent-sdk-provider-http'
import { openAiResponsesProtocol } from '@alvin0/ai-agent-sdk-protocol-responses'
import { frames } from './upgrade-stream-pipeline-fixture'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'http_layers.json')

async function sample() {
  const calls: unknown[] = []
  const headers = { 'X-Layer': 'route', 'X-Route': 'enabled' }
  const query = { group: 'a / b?', label: 'ß' }
  const adapter = createHttpProvider({
    displayName: 'Layers',
    protocol: openAiResponsesProtocol,
    baseUrl: 'https://example.invalid/v1',
    baseHeaders: { accept: 'text/event-stream', 'content-type': 'application/json', 'X-Base': 'yes' },
    headers, query, auth: { kind: 'none' },
    body: { data: { route: true, text: 'route', erase: true, list: [1] }, instructions: 'route' },
    models: [{
      id: 'gpt-6-luna', headers: { 'x-layer': 'model' },
      body: { data: { text: 'model', erase: null, list: [2, 3] }, instructions: null },
    }],
    fetch: async (input, init) => {
      const url = new URL(String(input))
      const fields = new Headers(init?.headers)
      const body = JSON.parse(String(init?.body))
      calls.push({
        path: url.pathname + url.search, data: body.data, instructions: body.instructions ?? null,
        headers: ['x-base', 'x-layer', 'x-route'].map(name => fields.get(name)),
      })
      return new Response(frames('responses').join(''), { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  headers['X-Route'] = 'changed'
  query.group = 'changed'
  const agent = { headers: { 'X-Layer': 'agent' }, body: { data: { text: 'agent', extra: 1 } } }
  for (const [model, extra] of [['gpt-6-luna', false], ['gpt-6-luna', true], ['other', false]] as const) {
    const context = extra ? { providerOptions: agent } : undefined
    for await (const part of adapter.stream({ provider: 'custom', model, messages: [] }, context)) {
      expect(part.type).not.toBe('error')
    }
  }
  return calls
}

it('applies captured route, model and agent request layers with independent null deletions', async () => {
  const report = await sample()
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
