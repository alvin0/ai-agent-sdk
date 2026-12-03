import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import {
  connectMcpStdio,
  createMcpStdioClient,
  McpConnectionError,
} from '@alvin0/ai-agent-sdk-mcp-node'

describe('MCP Node capability', () => {
  it('exposes only the stdio client boundary without hiding process creation', () => {
    expect(() => createMcpStdioClient({ command: '  ', serverName: 'empty' })).toThrow(/must not be empty/)
    expect(connectMcpStdio).toBeTypeOf('function')
  })

  it('applies an empty allowlist across real stdio discovery and refresh', async () => {
    const fixture = new URL('../../packages/mcp-node/fixtures/packed/server.mjs', import.meta.url)
    const connection = await connectMcpStdio({
      serverName: 'filtered-stdio',
      command: process.execPath,
      args: [fileURLToPath(fixture)],
      reconnect: false,
      toolFilter: { allow: [] },
      operationTimeoutMs: 3_000,
    })
    try {
      expect(connection.tools.names()).toEqual([])
      await connection.refreshTools()
      expect(connection.state.catalogRevision).toBe(2)
      expect(connection.tools.names()).toEqual([])
    } finally {
      await connection.close()
    }
    expect(connection.state.status).toBe('closed')
  })

  it('wraps stdio startup failure with one support-safe transactional cleanup report', async () => {
    const privateCommand = '/definitely-missing/PRIVATE_MCP_STDIO_COMMAND'
    let thrown: unknown
    try {
      await connectMcpStdio({
        serverName: 'missing-stdio-server',
        command: privateCommand,
        reconnect: false,
        operationTimeoutMs: 1_000,
        closeTimeoutMs: 100,
      })
    } catch (error: unknown) { thrown = error }

    expect(thrown).toBeInstanceOf(McpConnectionError)
    expect(thrown).toMatchObject({
      code: 'MCP_CONNECT_FAILED',
      cleanup: {
        state: 'closed',
        deadlineReached: false,
        unsettledOperations: 0,
      },
    })
    expect(JSON.stringify(thrown)).not.toContain(privateCommand)
    expect((thrown as Error).cause).toBeInstanceOf(Error)
  })
})
