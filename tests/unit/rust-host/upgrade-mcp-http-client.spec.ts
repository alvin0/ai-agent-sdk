import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createMcpHttpClient } from '@alvin0/ai-agent-sdk-mcp/client'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'mcp_http.json')

function reply(method: string) {
  if (method === 'server/discover') return {
    supportedVersions: ['2026-07-28'], capabilities: { tools: { listChanged: false } },
    ttlMs: 0, cacheScope: 'private', _meta: { 'io.modelcontextprotocol/serverInfo': { name: 'sample', version: '2' } },
  }
  if (method === 'initialize') return {
    protocolVersion: '2025-11-25', capabilities: { tools: {} }, serverInfo: { name: 'sample', version: '2' },
  }
  if (method === 'tools/list') return { tools: [
    { name: 'add', description: 'Add two numbers', inputSchema: { type: 'object' } },
  ] }
  if (method === 'tools/call') return {
    content: [{ type: 'text', text: '42' }], structuredContent: { sum: 42 },
  }
  throw new Error('unexpected RPC ' + method)
}

async function scenario(protocol: 'legacy' | undefined) {
  const calls: unknown[] = []
  let tokens = 0
  const connection = createMcpHttpClient({
    serverName: 'math', clientName: 'demo', clientVersion: '1.0', reconnect: false, legacySse: false,
    url: 'https://fixture.example/mcp', ...(protocol ? { protocol } : {}),
    transport: {
      ...protocol ? {} : { authProvider: { token: async () => 'offline-' + ++tokens } },
      async fetch(input, init) {
        const request = new Request(input, init)
        const headers = Object.fromEntries(request.headers.entries())
        const message = request.method === 'POST' ? await request.json() as { method: string, id?: number } : null
        calls.push({ method: request.method, message, headers })
        if (!message) return new Response(null, { status: 405 })
        if (!('id' in message)) return new Response(null, { status: 202 })
        const metadata = protocol ? {} : { resultType: 'complete', ttlMs: 0, cacheScope: 'private' }
        const result = { ...reply(message.method), ...metadata }
        return Response.json({ jsonrpc: '2.0', id: message.id, result })
      },
    },
  })
  try {
    await connection.connect()
    const { catalogRevision, status } = connection.state
    const names = connection.tools.names()
    const result = await connection.withClient(client => client.callTool({ name: 'add', arguments: { a: 2, b: 40 } }))
    return { calls, tokens, catalogRevision, names, status, result }
  } finally { await connection.close() }
}

async function refusal(renew: boolean) {
  const trace: string[] = []
  const connection = createMcpHttpClient({
    serverName: 'private', url: 'https://fixture.example/mcp', reconnect: false, legacySse: false,
    transport: {
      authProvider: {
        async token() { trace.push('token'); return 'offline-invalid' },
        ...renew ? { onUnauthorized: async ({ response }: { response: Response }) => {
          trace.push('refused-' + response.status)
        } } : {},
      },
      async fetch(input, init) {
        const request = new Request(input, init)
        trace.push(request.headers.get('authorization') ?? 'absent')
        return new Response(null, { status: 401, headers: { 'www-authenticate': 'Bearer realm="fixture"' } })
      },
    },
  })
  try {
    await expect(connection.connect()).rejects.toThrow()
    const { status, authorization } = connection.state
    return { trace, status, authorization }
  } finally { await connection.close() }
}

it('compares MCP initialization, catalog, tool request, headers, rotating tokens and refusal', async () => {
  const refused = [await refusal(false), await refusal(true)]
  const report = { http: [await scenario(undefined), await scenario('legacy')], refused }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
