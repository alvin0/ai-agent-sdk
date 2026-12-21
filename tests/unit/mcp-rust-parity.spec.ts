import { ToolCallId } from '@alvin0/ai-agent-sdk-core'
import { RecordingLogger } from './fixtures/integration-logger.ts'
import { InMemoryTransport, UnauthorizedError } from '@modelcontextprotocol/client'
import { McpServer } from '@modelcontextprotocol/server'
import { defineTool, ToolRegistry } from '@alvin0/ai-agent-sdk-core/tools'
import { connectGeneration } from '../../packages/mcp/src/client/connection-startup.ts'
import type { McpConnectionHost } from '../../packages/mcp/src/client/connection-host.ts'
import { callSdkTool } from '../../packages/mcp-server/src/server/advanced-calls.ts'
import { bridgeRemoteTool } from '../../packages/mcp/src/client/tool-bridge.ts'
import utf16 from '../fixtures/parity/mcp/utf16.json'
import remoteTool from '../fixtures/parity/mcp/remote-tool.json'
import startup from '../fixtures/parity/mcp/startup.json'
import serverTool from '../fixtures/parity/mcp/server-tool.json'
import { expect, it } from 'vitest'
import auth from '../fixtures/parity/mcp/auth.json'
import close from '../fixtures/parity/mcp/close.json'
import server from '../fixtures/parity/mcp/server.json'
import { createMcpServer } from '../../packages/mcp-server/src/preferred/server.ts'
import { selectRemoteTools } from '../../packages/mcp/src/client/catalog-policy.ts'
import { executeMcpClosePlan } from '../../packages/mcp/src/client/close.ts'
import client from '../fixtures/parity/mcp/client.json'
import http from '../fixtures/parity/mcp/http.json'
import { createGuardedMcpFetch } from '../../packages/mcp/src/client/http-security.ts'
import { mcpDispatch } from '../../packages/mcp/src/internal/rust-runtime/index.ts'

it.each(client)('replays the TypeScript MCP $operation fixture', ({ operation, input, expected }) => {
  const run = () => operation === 'catalogSelection' && 'names' in input
    ? selectRemoteTools(input.names!.map(name => ({ name })), input.filter).map(tool => tool.name)
    : mcpDispatch(operation, input)
  if ('error' in expected) expect(run).toThrow(expect.objectContaining(expected.error))
  else expect(run()).toEqual(expected.ok)
})

it.each(http.cases)('replays HTTP request policy for $method $path', async ({ method, path, expected }) => {
  const visited: unknown[] = []
  const cancelled: number[] = []
  const fetch = createGuardedMcpFetch(async (url, init) => {
    const index = visited.length
    const step: { status: number; location?: string; bytes?: number } = path[index]!
    visited.push({ url: String(url), method: init?.method, header: new Headers(init?.headers).get('x-fixture') })
    return new Response(new ReadableStream({ cancel() { cancelled.push(index) } }), {
      status: step.status,
      headers: {
        ...(step.location === undefined ? {} : { location: step.location }),
        ...(step.bytes === undefined ? {} : { 'content-length': String(step.bytes) }),
      },
    })
  }, http.options)
  const pending = fetch(http.base, { method, headers: { 'x-fixture': 'fixture' } })
  if ('status' in expected.outcome) {
    const response = await pending
    expect(response.status).toBe(expected.outcome.status)
    await response.body?.cancel()
  } else {
    await expect(pending).rejects.toMatchObject(expected.outcome)
  }
  expect({ visited, cancelled }).toEqual({ visited: expected.visited, cancelled: expected.cancelled })
})

it('rethrows a fetch rejection with its original identity', async () => {
  const value = { mcpFault: { name: 'Error', message: 'opaque user object' } }
  const fetch = createGuardedMcpFetch(async () => { throw value }, http.options)
  await expect(fetch(http.base)).rejects.toBe(value)
})

it.each(close)('replays original close outcomes for $states', async ({ states, aborted, expected }) => {
  const controller = new AbortController()
  if (aborted) controller.abort(new Error('stop'))
  const report = await executeMcpClosePlan({
    family: 'mcp-http-client', timeoutMs: 10, signal: controller.signal,
    tasks: states.map(state => async () => {
      if (state === 'pending') await new Promise(() => {})
      if (state === 'failed') throw new Error('private cleanup information')
    }),
  })
  expect(report).toEqual(expected)
})

it.each(server)('preserves the MCP HTTP response for $body', async ({ method, body, expected }) => {
  const reply = await createMcpServer({ id: 'recorded', maxRequestBytes: 256 }).handle(new Request(
    'https://example.org/mcp', {
      method, body: typeof body === 'string' ? body : JSON.stringify(body),
      headers: { accept: 'application/json, text/event-stream', 'content-type': 'application/json' },
    },
  ))
  expect({ status: reply.status, type: reply.headers.get('content-type'), body: await reply.text() }).toEqual(expected)
})

it.each(auth)('replays the original unauthorized transition for $input', ({ input, expected }) => {
  expect(mcpDispatch('unauthorized', input)).toEqual(expected)
})

it.each(startup)('replays TypeScript startup with $mode', async ({ mode, expected }) => {
  const [client, server] = InMemoryTransport.createLinkedPair()
  const peer = new McpServer({ name: 'fixture', version: '1.0.0' }, { capabilities: { tools: {} } })
  peer.registerTool('sample', {}, async () => ({ content: [] }))
  await peer.connect(server)
  const trace: unknown[] = []
  const host = {
    options: { protocol: 'legacy' }, currentState: {}, serverName: 'fixture', integrationFamily: 'mcp-http-client',
    operationTimeoutMs: 500, maxTools: 100, maxCatalogBytes: 10_000, authenticationKind: 'bearer',
    transportFactory() {
      trace.push('primary')
      if (mode === 'success') return client
      if (mode === 'unauthorized') throw new UnauthorizedError('fixture unauthorized')
      if (mode === 'abort') throw new DOMException('fixture stopped', 'AbortError')
      throw new Error('fixture unavailable')
    },
    ...(mode === 'fallback' || mode === 'abort' ? { fallbackTransportFactory() {
      trace.push('fallback')
      return client
    } } : {}),
    registry: new ToolRegistry(), toolDisposers: [], pendingToolSyncs: 0,
    syncTail: Promise.resolve(), catalogRevision: 0,
    reconnectAttempts: 0, closed: false, current: undefined as McpConnectionHost['current'],
    acceptsGeneration(generation: McpConnectionHost['current']) { return generation === host.current },
    generationDown() {},
    scheduleReconnect() { trace.push('reconnect') },
    markConnected() { trace.push('connected') },
    async closeGeneration(generation: NonNullable<McpConnectionHost['current']>) {
      trace.push('close')
      await generation.close()
      return true
    },
    publish: ((status, _attempt, _error, details) => {
      trace.push(status)
      if (details?.protocol) trace.push(details.protocol.fallback)
    }) satisfies McpConnectionHost['publish'],
  } as unknown as McpConnectionHost
  try {
    await connectGeneration(host, false)
  } catch (error) {
    trace.push((error as Error).message)
  } finally {
    await host.current?.close()
    await peer.close()
  }
  expect(trace).toEqual(expected)
})

it.each(serverTool)('replays server tool behavior for $input', async ({ input, args, expected }) => {
  const catalog = new ToolRegistry()
  catalog.register(defineTool({
    name: 'add', description: 'Add values.', parameters: { type: 'object' },
    execute: value => {
      const { a, b } = value as { a: number; b: number }
      return { sum: a + b }
    },
  }))
  catalog.register(defineTool({
    name: 'fail', description: 'Throw an error.', parameters: { type: 'object' },
    execute: () => { throw new Error('fixture failed') },
  }))
  const result = await callSdkTool({
    name: 'fixture', version: '1.0.0', maxInputBytes: input.maxInputBytes, maxOutputBytes: input.maxOutputBytes,
    ...(input.hasCatalog ? { tools: catalog } : {}),
  }, input.name, args, { mcpReq: { id: 1, signal: new AbortController().signal, log: async () => {} } } as unknown as
    Parameters<typeof callSdkTool>[3])
  expect(result).toEqual(expected)
})

it.each(utf16)('preserves isolated UTF-16 units for $operation', ({ operation, input, expected }) => {
  expect(mcpDispatch(operation, JSON.parse(input))).toEqual((JSON.parse(expected) as { Ok: unknown }).Ok)
})

it.each(remoteTool)('replays remote tool result handling with $maxBytes bytes', async ({ maxBytes, result, expected }) => {
  type Owner = Parameters<typeof bridgeRemoteTool>[0]
  const generation = { callTool: async () => result } as unknown as ReturnType<Owner['generation']>
  const logger = new RecordingLogger()
  const tool = bridgeRemoteTool({
    serverName: 'fixture', toolCallTimeoutMs: 500, maxToolResultBytes: maxBytes,
    integrationFamily: 'mcp-http-client', trustReadOnlyAnnotations: false,
    generation: () => generation, authorizationFailure: async () => {},
  }, 'fixture', { name: 'run', inputSchema: { type: 'object' } })
  const context: Parameters<typeof tool.execute>[1] = {
    turn: 1, step: 1, callId: ToolCallId('fixture'), toolName: 'fixture',
    signal: new AbortController().signal, logger, concludeTurn() {}, addContext() {},
  }
  const pending = tool.execute({}, context)
  if ('error' in expected) await expect(pending).rejects.toMatchObject(expected.error!)
  else await expect(pending).resolves.toEqual(expected.result)
})
