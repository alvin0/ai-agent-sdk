import { describe, expect, it, vi } from 'vitest'
import { Client, InMemoryTransport } from '@modelcontextprotocol/client'
import { McpClientConnection } from '@alvin0/ai-agent-sdk-mcp/client'
import { createSdkMcpServer } from '@alvin0/ai-agent-sdk-mcp/server'
import { ToolRegistry, defineTool } from '@alvin0/ai-agent-sdk-core/tools'

function resolveLater<T>() {
  let resolve = (_value: T): void => undefined
  const promise = new Promise<T>(complete => { resolve = complete })
  return { promise, resolve }
}

type ToolRows = Awaited<ReturnType<Client['listTools']>>['tools']

function remote(name: string): ToolRows[number] {
  return { name, inputSchema: { type: 'object' } }
}

async function serverWithTool(name: string) {
  const pair = InMemoryTransport.createLinkedPair()
  const tools = new ToolRegistry()
  tools.register(defineTool({ name, description: name, parameters: { type: 'object' }, execute: () => true }))
  const server = createSdkMcpServer({ name, version: '1.0.0', tools })
  await server.connect(pair[1])
  return { transport: pair[0], server }
}

async function startDelayedRefresh(connection: McpClientConnection) {
  const entered = resolveLater<void>()
  const reply = resolveLater<{ tools: ToolRows }>()
  await connection.withClient<Client, void>(client => {
    client.listTools = (() => {
      entered.resolve()
      return reply.promise
    }) as typeof client.listTools
    return Promise.resolve()
  })
  const refreshing = connection.refreshTools()
  await entered.promise
  return { refreshing, reply }
}

describe('MCP catalog and reconnect policy', () => {
  it('applies allow and deny in source order with exact UTF-16 names and atomic duplicate failure', async () => {
    const { transport, server } = await serverWithTool('initial')
    const allowedSurrogate = 'pair-\ud800'
    const deniedSurrogate = 'pair-\ud801'
    const connection = new McpClientConnection({
      serverName: 'catalog', reconnect: false,
      toolFilter: {
        allow: ['initial', 'last', 'first', 'last', allowedSurrogate, deniedSurrogate],
        deny: [deniedSurrogate],
      },
    }, () => transport)
    try {
      await connection.connect()
      const catalog = connection.tools
      let rows = ['first', deniedSurrogate, 'not-allowed', allowedSurrogate, 'last'].map(remote)
      await connection.withClient<Client, void>(async client => {
        client.listTools = (async () => ({ tools: rows })) as typeof client.listTools
      })
      await connection.refreshTools()
      const names = ['first', allowedSurrogate, 'last'].map(name => 'mcp__catalog__' + name)
      expect(catalog.names()).toEqual(names)
      const published = catalog.get(names[0]!)
      const revision = connection.state.catalogRevision
      rows = [...rows, remote('first')]
      await expect(connection.refreshTools()).rejects.toThrow(/duplicate tool name 'mcp__catalog__first'/)
      expect(connection.tools).toBe(catalog)
      expect(connection.state.catalogRevision).toBe(revision)
      expect(catalog.get(names[0]!)).toBe(published)
      expect(catalog.names()).toEqual(names)
    } finally {
      await connection.close()
      await server.close()
    }
  })

  it('rejects stale refresh commits across disconnect, replacement and close', async () => {
    const first = await serverWithTool('first')
    const second = await serverWithTool('second')
    const candidates = [first.transport, second.transport]
    const published: string[][] = []
    const connection = new McpClientConnection({
      serverName: 'race', reconnect: { initialDelayMs: 500, maxDelayMs: 5_000 },
      onStateChange: () => { published.push([...connection.tools.names()]) },
    }, () => candidates.shift()!)
    try {
      await connection.connect()
      const oldTool = connection.tools.get('mcp__race__first')
      const stale = await startDelayedRefresh(connection)
      await first.transport.close()
      expect(connection.tools.get('mcp__race__first')).toBe(oldTool)
      const reconnecting = connection.connect()
      stale.reply.resolve({ tools: [remote('stale-disconnect')] })
      await stale.refreshing
      await reconnecting
      expect(connection.tools.names()).toEqual(['mcp__race__second'])
      const onClose = await startDelayedRefresh(connection)
      const closing = connection.close()
      onClose.reply.resolve({ tools: [remote('stale-close')] })
      await Promise.all([onClose.refreshing, closing])
      expect(connection.state.status).toBe('closed')
      expect(connection.tools.names()).toEqual([])
      expect(published.flat()).not.toContain('mcp__race__stale-disconnect')
      expect(published.flat()).not.toContain('mcp__race__stale-close')
    } finally {
      await connection.close()
      await first.server.close()
      await second.server.close()
    }
  })

  it('resets the recorded backoff attempt after a stable connection', async () => {
    const generations = await Promise.all(['first', 'second', 'third'].map(serverWithTool))
    const candidates = [...generations]
    vi.useFakeTimers({ toFake: ['Date'] })
    const connection = new McpClientConnection({
      serverName: 'stable', reconnect: { initialDelayMs: 500, maxDelayMs: 5_000, maxAttempts: 2 },
    }, () => candidates.shift()!.transport)
    try {
      for (const [index, generation] of generations.entries()) {
        vi.setSystemTime(index * 100)
        await connection.connect()
        if (index === 2) vi.setSystemTime(5_200)
        await generation.transport.close()
        expect(connection.state.status).toBe('reconnecting')
        expect(connection.state.attempt).toBe(index === 1 ? 2 : 1)
      }
    } finally {
      await connection.close()
      vi.useRealTimers()
      for (const generation of generations) await generation.server.close()
    }
  })
})
