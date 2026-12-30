import { createInterface } from 'node:readline'

const trace: unknown[] = []
const server = { 'io.modelcontextprotocol/serverInfo': { name: 'calculator', version: '1.0' } }

function answer(method: string) {
  if (method === 'server/discover') {
    return { supportedVersions: ['2026-07-28'], capabilities: { tools: { listChanged: false } } }
  }
  if (method === 'tools/list') {
    return { tools: [{ name: 'add', description: 'Add numbers', inputSchema: { type: 'object' } }] }
  }
  if (method !== 'tools/call') throw new Error('unexpected request')
  const structuredContent = { trace, marker: process.env.MCP_FIXTURE }
  return { content: [{ type: 'text', text: '42' }], structuredContent }
}

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity })
for await (const line of lines) {
  const message = JSON.parse(line)
  trace.push(message)
  const result = { ...answer(message.method), resultType: 'complete', ttlMs: 0, cacheScope: 'private', _meta: server }
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: message.id, result }) + '\r\n')
}
