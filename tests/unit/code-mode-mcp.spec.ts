import { expect, it, vi } from 'vitest'
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { defineTool, ToolRegistry, type ToolCatalog } from '@alvin0/ai-agent-sdk-core/tools'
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
    expect(typeof declarations).toBe('string')
    expect(Buffer.byteLength(String(declarations))).toBeLessThanOrEqual(24 * 1024)
    expect(declarations).toContain('/* Omitted')
    expect(tool.description?.endsWith(String(declarations))).toBe(true)
  } finally { await connection.closeWithReport() }
})
