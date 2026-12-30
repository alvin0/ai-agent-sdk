import { readFileSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { expect, it } from 'vitest'
import { connectMcpStdio, createMcpStdioClient, McpConnectionError } from '@alvin0/ai-agent-sdk-mcp-node'

import { createSdkMcpHandler } from '@alvin0/ai-agent-sdk-mcp/server'
import { ToolRegistry, defineTool } from '@alvin0/ai-agent-sdk-core/agent'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'mcp_peers.json')
const options = { serverName: 'math', clientName: 'demo', clientVersion: '1.0', reconnect: false } as const

async function scenario(home: string) {
  const connection = await connectMcpStdio({
    ...options, command: process.execPath, env: { HOME: home, MCP_FIXTURE: '🍎' },
    args: [fileURLToPath(new URL('./stdio-peer-fixture.ts', import.meta.url))],
  })
  try {
    const first = connection.state.catalogRevision
    await connection.refreshTools()
    const { catalogRevision, status } = connection.state
    const names = connection.tools.names()
    const result = await connection.withClient(client => client.callTool({ name: 'add', arguments: { a: 2, b: 40 } }))
    return { first, catalogRevision, names, status, result }
  } finally {
    await connection.close()
    expect(connection.state.status).toBe('closed')
  }
}

async function failure() {
  const command = '/missing/PRIVATE_MCP_COMMAND'
  try {
    await connectMcpStdio({ ...options, command, operationTimeoutMs: 1_000, closeTimeoutMs: 100 })
  } catch (error) {
    if (!(error instanceof McpConnectionError)) throw error
    const { code, stage, failure } = error
    expect(JSON.stringify(failure)).not.toContain(command)
    return { code, stage, failure }
  }
  throw new Error('expected process failure')
}

async function invoke(server: ReturnType<typeof createSdkMcpHandler>, body: unknown) {
  const headers = { 'content-type': 'application/json', accept: 'application/json, text/event-stream' }
  const request = new Request('https://fixture.example/mcp', { method: 'POST', headers, body: JSON.stringify(body) })
  const response = await server.fetch(request)
  const source = await response.text()
  const payload = source.split('\n').find(line => line.startsWith('data:'))?.slice(5) ?? source
  return { request: body, reply: JSON.parse(payload) }
}

async function serverCases(maxOutputBytes: number) {
  const trace: string[] = []
  const tools = new ToolRegistry()
  tools.register(defineTool({
    name: 'echo', description: 'Repeat a word',
    parameters: {
      type: 'object', properties: { word: { type: 'string' } },
      required: ['word'], additionalProperties: false,
    },
    parse: raw => raw as { word: string },
    execute: ({ word }) => { trace.push(word); return { echo: word } },
  }))
  const handler = createSdkMcpHandler({
    name: 'test', version: '1.0', tools, maxInputBytes: 30, maxOutputBytes,
  })
  const jsonrpc = '2.0'
  const calls = []
  try {
    calls.push(await invoke(handler, { jsonrpc, id: 'catalog', method: 'tools/list', params: {} }))
    for (const [index, word] of ['hello', '🍎'.repeat(12), 'last'].entries()) {
      const params = { name: 'echo', arguments: { word } }
      calls.push(await invoke(handler, { jsonrpc, id: index, method: 'tools/call', params }))
    }
  } finally { await handler.close() }
  return { maxOutputBytes, trace, calls }
}

it('compares stdio and server calls, catalog, limits and cleanup', async () => {
  const errors = []
  for (const command of ['', '  ', '\uFEFF\t']) {
    try { createMcpStdioClient({ ...options, command }) } catch (error) {
      if (!(error instanceof TypeError)) throw error
      errors.push(error.message)
    }
  }
  expect(errors).toHaveLength(3)
  const home = mkdtempSync(join(tmpdir(), 'sdk-stdio-'))
  const success = await scenario(home).finally(() => rmSync(home, { force: true, recursive: true }))
  const servers = [await serverCases(1024), await serverCases(2)]
  const report = { stdio: { errors, failed: await failure(), success }, servers }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
