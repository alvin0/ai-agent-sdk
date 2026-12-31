import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createSdkMcpHandler } from '@alvin0/ai-agent-sdk-mcp/server'
import type { SdkMcpHandlerOptions } from '@alvin0/ai-agent-sdk-mcp/server'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_server_options.json')
const version = '2026-07-28'
const identity = { 'io.modelcontextprotocol/protocolVersion': version }
const meta = { ...identity, 'io.modelcontextprotocol/clientCapabilities': {},
  'io.modelcontextprotocol/clientInfo': { name: 'fixture', version: '1' } }

async function probe(options: SdkMcpHandlerOptions, mode: string, modern: boolean) {
  const events: unknown[] = []
  const agent = defineAgent({ id: 'fixture', provider: 'fixture', model: 'mock', instructions: 'Offline.' })
  const handler = createSdkMcpHandler({
    name: 'limited', version: '1', exposeInternalErrors: mode === 'expose',
    operationTimeoutMs: mode === 'hang' ? 50 : 10_000, teardownTimeoutMs: 20, observerTimeoutMs: 20,
    agents: [{
      name: 'ask', agent, createSession({ request }) {
        events.push(request.era)
        if (mode === 'hang') return new Promise<never>(() => {})
        throw new Error('fictional host failure')
      },
    }],
    onError(error, ctx) {
      events.push([ctx, error instanceof Error ? error.name : typeof error])
      throw new Error('observer')
    },
  }, { ...options, onerror(error) { events.push(['rejected', error.message]) } })
  const params = {
    name: 'ask', arguments: { input: 'ask' }, ...(modern ? { _meta: mode === 'bad' ? identity : meta } : {}),
  }
  const message = { jsonrpc: '2.0', id: 7, method: 'tools/call', params }
  const request = new Request('https://fixture.example/mcp', {
    method: 'POST', headers: {
      'content-type': 'application/json', accept: 'application/json, text/event-stream',
      ...(modern ? { 'mcp-protocol-version': version, 'mcp-method': 'tools/call', 'mcp-name': 'ask' } : {}),
    }, body: JSON.stringify(message),
  })
  try {
    const response = await handler.fetch(request)
    const text = await response.text()
    const source = text.split('\n').find(line => line.startsWith('data:'))?.slice(5) ?? text
    const reply: unknown = JSON.parse(source)
    return { status: response.status, mime: response.headers.get('content-type'), reply, events }
  } finally {
    await handler.close()
  }
}

it('observes redaction, timeout and MCP HTTP response modes', async () => {
  const observed = {
    private: await probe({}, 'private', false),
    expose: await probe({}, 'expose', false),
    timeout: await probe({}, 'hang', false),
    reject: await probe({ legacy: 'reject' }, 'private', false),
    invalid: await probe({}, 'bad', true),
    modern: await probe({}, 'private', true),
    json: await probe({ responseMode: 'json' }, 'private', true),
    sse: await probe({ responseMode: 'sse' }, 'private', true),
  }
  expect(observed).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
