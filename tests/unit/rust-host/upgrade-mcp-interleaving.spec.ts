import { readFileSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'
import { createMcpHttpClient } from '@alvin0/ai-agent-sdk-mcp/client'
import { connectMcpStdio } from '@alvin0/ai-agent-sdk-mcp-node'

const root = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(root, 'mcp_interleaving.json')
const options = { serverName: 'peer', reconnect: false, operationTimeoutMs: 2_000 } as const

async function stdio(home: string, mode: string) {
  const connection = await connectMcpStdio({
    ...options, protocol: 'legacy', command: process.execPath, env: { HOME: home },
    args: [fileURLToPath(new URL('./stdio-ping-fixture.ts', import.meta.url)), mode],
  })
  try {
    await connection.refreshTools()
    if (mode === 'cancel') {
      const abort = new AbortController()
      const call = connection.withClient(client => client.callTool({ name: 'echo' }, { signal: abort.signal }))
      const timer = setTimeout(() => abort.abort('stop'), 100)
      try { await expect(call).rejects.toBeDefined() } finally { clearTimeout(timer) }
    }
    return await connection.withClient(client => client.callTool({ name: 'echo', arguments: {} }))
  } finally {
    await connection.close()
  }
}

function stream(id: number, method: string) {
  const frames = []
  if (id === 1) {
    frames.push({ id: 'p', method: 'ping' }, { id: 11, method: 'fixture/unknown' })
    frames.push({ id: 999, result: {} })
  }
  const result = method === 'tools/list'
    ? { tools: [{ name: 'echo', description: 'Answer', inputSchema: { type: 'object' } }] }
    : { content: [{ type: 'text', text: '🍎' }], structuredContent: { id } }
  frames.push({ id, result })
  const wire = frames.map(frame =>
    'event: message\r\ndata: ' + JSON.stringify({ jsonrpc: '2.0', ...frame }) + '\r\n\r\n')
  const bytes = new TextEncoder().encode(': hello\r\n\r\n' + wire.join(''))
  const headers = { 'content-type': 'text/event-stream; charset=utf-8' }
  return new Response(new ReadableStream({
    start(controller) {
      for (const byte of bytes) controller.enqueue(Uint8Array.of(byte))
      controller.close()
    },
  }), { headers })
}

async function http() {
  const replies: unknown[] = []
  const connection = createMcpHttpClient({
    ...options, protocol: 'legacy', legacySse: false, url: 'https://fixture.example/mcp',
    transport: {
      async fetch(input, init) {
        const request = new Request(input, init)
        if (request.method !== 'POST') return new Response(null, { status: 405 })
        const message = await request.json() as { id: number, method?: string }
        if (!message.method) replies.push(message)
        if (!message.method || !('id' in message)) return new Response(null, { status: 202 })
        if (message.method === 'initialize') return Response.json({ jsonrpc: '2.0', id: message.id,
          result: { protocolVersion: '2025-11-25', capabilities: { tools: {} },
            serverInfo: { name: 'peer', version: '1' } },
        })
        return stream(message.id, message.method)
      },
    },
  })
  try {
    await connection.connect()
    await connection.refreshTools()
    const call = await connection.withClient(client => client.callTool({ name: 'echo', arguments: {} }))
    return { replies, call }
  } finally { await connection.close() }
}

it('keeps RPC ids aligned across server requests, late replies and split SSE', async () => {
  const home = mkdtempSync(join(tmpdir(), 'sdk-peer-'))
  try {
    const cancel = await stdio(home, 'cancel')
    const report = { cancel, ping: await stdio(home, 'ping'), stray: await stdio(home, 'stray'), http: await http() }
    expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
  } finally { rmSync(home, { force: true, recursive: true }) }
})
