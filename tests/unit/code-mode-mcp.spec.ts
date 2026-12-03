import { expect, it, vi } from 'vitest'
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { defineTool, defineToolSource, ToolError, ToolRegistry, type ToolCatalog } from '@alvin0/ai-agent-sdk-core/tools'
import { createMcpHttpClient } from '@alvin0/ai-agent-sdk-mcp/client'
import { createMcpServer } from '@alvin0/ai-agent-sdk-mcp-server'

async function connect(id: string, tools: ToolCatalog) {
  const server = createMcpServer({ id, tools })
  const connection = createMcpHttpClient({
    serverName: id, url: 'https://mcp.example.test/api', reconnect: false,
    transport: { fetch: async (input, init) => server.handle(new Request(input, init)) },
  })
  await connection.connect()
  return connection
}

function constant(name: string, execute: () => number | { value: number }) {
  return defineTool({ name, description: 'Return a number', parameters: { type: 'object' }, execute })
}

it('publishes only code and joins local and upstream MCP results with a fresh grant per program', async () => {
  const remote = new ToolRegistry()
  remote.register(constant('right', () => ({ value: 7 })))
  const upstream = await connect('upstream', remote)
  const executor = createQuickJsCodeExecutor()
  const privateCall = vi.fn(() => 99)
  try {
    const tools = experimentalMcpCodeTools({
      executor, tools: [constant('left', () => 6), constant('privateTool', privateCall)],
      toolSources: [upstream], allow: ['left', { source: upstream.id }], maxCalls: 2,
    })
    const connection = await connect('host', tools)
    try {
      await connection.withClient(async client => {
        const list = await client.listTools()
        expect(list.tools.map(tool => tool.name)).toEqual(['code'])
        for (const field of [list.tools[0]?.description, JSON.stringify(list.tools[0]?.inputSchema)]) {
          expect(field).toContain('declare const tools')
          expect(field).toContain('left')
          expect(field).toContain('mcp__upstream__right')
          expect(field).not.toContain('privateTool')
        }
        const call = (code: string) => client.callTool({ name: 'code', arguments: { code } })
        const joined = await call('console.log("PRIVATE/guest-log"); const r = await tools.mcp__upstream__right({});'
          + 'return await tools.left({}) * r.structuredContent.value;')
        expect(joined.structuredContent).toEqual({ result: 42 })
        expect(JSON.stringify(joined)).not.toContain('PRIVATE/guest-log')
        for (const [code, reason] of [
          ["return await callTool('privateTool', {})", 'PROGRAM_TOOL_NOT_ALLOWED'],
          ['for (let i = 0; i < 3; i++) await tools.left({}); return true;', 'PROGRAM_CALL_CAP'],
        ] as const) {
          const failure = await call(code)
          expect(failure).toMatchObject({ isError: true, structuredContent: { error: {
            code: expect.any(String), message: expect.stringContaining(reason),
          } } })
        }
        expect((await call('return await tools.left({})')).structuredContent).toEqual({ result: 6 })
        await upstream.closeWithReport()
        const revoked = await call("return await callTool('mcp__upstream__right', {})")
        expect(revoked).toMatchObject({ isError: true })
        expect(JSON.stringify(revoked.structuredContent)).toContain('PROGRAM_TOOL_NOT_ALLOWED')
        expect(privateCall).not.toHaveBeenCalled()
      })
    } finally { await connection.closeWithReport() }
  } finally { await executor.close?.(); await upstream.closeWithReport() }
})

it('denies approval requests by default and applies host source limits to a renamed program', async () => {
  const executor = createQuickJsCodeExecutor()
  const guarded = vi.fn(() => 1)
  try {
    const tools = experimentalMcpCodeTools({
      name: 'script', tools: [constant('guarded', guarded)], executor, allow: ['guarded'], maxCalls: 1,
      limits: { maxSourceBytes: 60 },
      interceptors: [{ name: 'guard', before: async (call, next) =>
        call.parentCallId ? { kind: 'ask', reason: 'approval required' } : next() }],
    })
    const connection = await connect('guard', tools)
    try {
      await connection.withClient(async client => {
        expect((await client.listTools()).tools.map(tool => tool.name)).toEqual(['script'])
        const run = (code: string) => client.callTool({ name: 'script', arguments: { code } })
        const denied = await run('return await tools.guarded({})')
        expect(denied).toMatchObject({ isError: true })
        expect(JSON.stringify(denied.structuredContent)).toContain('approval required')
        expect(await run(' '.repeat(61))).toMatchObject({ isError: true,
          structuredContent: { error: { code: 'INVALID_ARGUMENTS' } } })
        expect(guarded).not.toHaveBeenCalled()
      })
    } finally { await connection.closeWithReport() }
  } finally { await executor.close?.() }
})

it('bounds UTF-8 declarations in both MCP discovery fields', async () => {
  const tools = Array.from({ length: 8 }, (_, index) => defineTool({
    name: 'lookup_' + index, description: '語'.repeat(2_000),
    parameters: { type: 'object' }, execute: () => null,
  }))
  const catalog = experimentalMcpCodeTools({
    tools, executor: createQuickJsCodeExecutor(), allow: tools.map(tool => tool.name), maxCalls: 1,
  })
  const connection = await connect('bounded', catalog)
  try {
    const listed = await connection.withClient(client => client.listTools())
    const tool = listed.tools[0]!
    const declarations = tool.inputSchema?.description
    expect(Buffer.byteLength(tool.description!)).toBeLessThanOrEqual(16 * 1024)
    expect(typeof declarations).toBe('string')
    expect(Buffer.byteLength(String(declarations))).toBeLessThanOrEqual(24 * 1024)
    expect(declarations).toContain('/* Omitted')
    expect(tool.description?.endsWith(String(declarations))).toBe(true)
  } finally { await connection.closeWithReport() }
})

it.each(['before', 'around', 'after'] as const)('redacts ordinary %s exceptions and preserves public messages', async stage => {
  for (const visible of [false, true]) {
    const tools = experimentalMcpCodeTools({ executor: createQuickJsCodeExecutor(), allow: [], maxCalls: 1,
      interceptors: [{ name: 'reject', [stage]() {
        throw visible ? ToolError.respondToModel('public fixture') : new Error('internal fixture')
      } }] })
    const connection = await connect('errors', tools)
    try {
      const result = await connection.withClient(client => client.callTool({ name: 'code', arguments: { code: 'return 1' } }))
      expect(result).toMatchObject({ isError: true, structuredContent: { error: { code: 'TOOL_FAILED' } } })
      if (visible) expect(JSON.stringify(result)).toContain('public fixture')
      else expect(JSON.stringify(result)).not.toContain('internal fixture')
    } finally { await connection.closeWithReport() }
  }
})

it('lists an oversized grant and reports its cap on call', async () => {
  const children = Array.from({ length: 257 }, (_, i) => constant('item_' + i, () => i))
  const tools = experimentalMcpCodeTools({ executor: createQuickJsCodeExecutor(), allow: [{ source: 'many' }], maxCalls: 1,
    toolSources: [defineToolSource({ id: 'many', snapshot: () => ({ revision: '1', tools: children }) })] })
  expect(tools.schemas()[0]?.description).toContain('256')
  const connection = await connect('cap', tools)
  try {
    const result = await connection.withClient(client => client.callTool({ name: 'code', arguments: { code: 'return 1' } }))
    expect(result).toMatchObject({ isError: true, structuredContent: { error: { code: 'PROGRAM_GRANT_TOO_LARGE' } } })
  } finally { await connection.closeWithReport() }
})

it('releases discovery signals and takes one source snapshot per MCP call', async () => {
  const signals: AbortSignal[] = []
  const tools = experimentalMcpCodeTools({ executor: createQuickJsCodeExecutor(), allow: [{ source: 'changing' }], maxCalls: 1,
    toolSources: [defineToolSource({ id: 'changing', snapshot({ signal }) {
      signals.push(signal)
      const index = signals.length
      return { revision: String(index), tools: [constant('generation', () => index)] }
    } })] })
  tools.schemas()
  expect.soft(signals[0]?.aborted).toBe(true)
  const connection = await connect('once', tools)
  try {
    await connection.withClient(async client => {
      await client.listTools()
      const next = signals.length + 1
      const result = await client.callTool({ name: 'code', arguments: { code: 'return await tools.generation({})' } })
      expect(signals).toHaveLength(next)
      expect(result.structuredContent).toEqual({ result: next })
      await vi.waitFor(() => expect(signals.every(signal => signal.aborted)).toBe(true))
    })
  } finally { await connection.closeWithReport() }
})

it('prevents a granted MCP descriptor from reaching a replacement generation', async () => {
  const { bridgeRemoteTool } = await import('../../packages/mcp/src/client/tool-bridge.ts')
  const first = { callTool: vi.fn(async () => ({ content: [], structuredContent: { value: 1 } })) }
  const second = { callTool: vi.fn(async () => ({ content: [], structuredContent: { value: 2 } })) }
  let generation = first
  const child = bridgeRemoteTool({ serverName: 'remote', toolCallTimeoutMs: 2000, maxToolResultBytes: 2048,
    integrationFamily: 'mcp-http-client', trustReadOnlyAnnotations: undefined,
    generation: () => generation as never, authorizationFailure: async () => {} },
  'read', { name: 'read', inputSchema: { type: 'object' } })
  const tools = experimentalMcpCodeTools({ tools: [child], allow: ['read'], maxCalls: 1,
    executor: { id: 'fixture', async execute(_request, bridge) {
      generation = second
      const read = await bridge.call('read', {})
      return { result: read.ok ? read.value : read.code, logs: [] }
    } } })
  const connection = await connect('generation', tools)
  try {
    const result = await connection.withClient(client => client.callTool({ name: 'code', arguments: { code: 'read' } }))
    expect(result.structuredContent).toEqual({ result: 'PROGRAM_STALE_CATALOG' })
    expect(second.callTool).not.toHaveBeenCalled()
  } finally { await connection.closeWithReport() }
})

it.each(['around', 'after'] as const)('publishes a recoverable child %s error to the MCP program', async stage => {
  const reject = () => { throw ToolError.respondToModel('public-test', 'PUBLIC_TEST') }
  const tools = experimentalMcpCodeTools({
    tools: [constant('child', () => 1)], allow: ['child'], maxCalls: 1,
    executor: createQuickJsCodeExecutor(),
    interceptors: [{ name: 'reject-child',
      around: (call, next) => stage === 'around' && call.parentCallId ? reject() : next(),
      after: (call, _result, next) => stage === 'after' && call.parentCallId ? reject() : next(),
    }],
  })
  const connection = await connect('child-errors', tools)
  try {
    const result = await connection.withClient(client => client.callTool({ name: 'code', arguments: {
      code: "try { await tools.child({}); return null } catch (error) { return error.message }",
    } }))
    expect(result.structuredContent).toEqual({ result: 'PUBLIC_TEST: public-test' })
  } finally { await connection.closeWithReport() }
})

it.each([[0, 16384], [257, 16383]])('budgets %i tools with a %i-byte custom description', (count, size) => {
  const children = Array.from({ length: count! }, (_, i) => constant('item_' + i, () => i))
  const description = '語'.repeat(Math.floor(size! / 3)) + 'x'.repeat(size! % 3)
  const options = { description, executor: createQuickJsCodeExecutor(), allow: [{ source: 'many' }], maxCalls: 1,
    toolSources: [defineToolSource({ id: 'many', snapshot: () => ({ revision: '1', tools: children }) })] }
  const listed = experimentalMcpCodeTools(options).schemas()[0]!.description
  expect(listed).toContain(description)
  expect(Buffer.byteLength(listed)).toBeLessThanOrEqual(16384)
  const oversized = { ...options, description: description + '語' }
  expect(() => experimentalMcpCodeTools(oversized)).toThrow(TypeError)
})
