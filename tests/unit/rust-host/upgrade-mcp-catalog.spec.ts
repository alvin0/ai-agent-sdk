import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createMcpHttpClient } from '@alvin0/ai-agent-sdk-mcp/client'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'mcp_catalog.json')
const item = {
  name: 'read', inputSchema: { type: 'object' }, outputSchema: { type: 'object' },
  annotations: { readOnlyHint: true },
}

async function discover(trust: boolean, duplicate = false) {
  const client = createMcpHttpClient({
    serverName: 'files', url: 'https://files.example/mcp', reconnect: false, protocol: 'legacy', legacySse: false,
    trustReadOnlyAnnotations: trust,
    transport: {
      async fetch(input, init) {
        const request = new Request(input, init)
        if (request.method === 'GET') return new Response(null, { status: 405 })
        const { id, method } = await request.json() as { id?: number, method: string }
        if (id === undefined) return new Response(null, { status: 202 })
        const info = { name: 'files', version: '1' }
        const tools = duplicate ? [item, item] : [item]
        const result = method === 'initialize'
          ? { serverInfo: info, protocolVersion: '2025-11-25', capabilities: { tools: {} } }
          : { tools }
        return Response.json({ jsonrpc: '2.0', id, result })
      },
    },
  })
  try {
    await client.connect()
    const tool = client.tools.get('mcp__files__read')
    return {
      name: tool?.name, description: tool?.description, concurrent: !!tool?.isConcurrencySafe,
      schema: tool?.experimentalOutputSchema,
    }
  } catch (error) {
    return error instanceof Error ? error.message : String(error)
  } finally {
    await client.close()
  }
}

it('publishes MCP schemas and rejects duplicate names before replacing the catalog', async () => {
  const report = [await discover(false), await discover(true), await discover(true, true)]
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
