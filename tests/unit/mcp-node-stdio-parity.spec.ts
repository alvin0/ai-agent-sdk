import { describe, expect, it, vi } from 'vitest'
import { connectMcpStdio, createMcpStdioClient, McpConnectionError } from '@alvin0/ai-agent-sdk-mcp-node'
import { McpClientConnection } from '@alvin0/ai-agent-sdk-mcp/client'
import fixture from '../fixtures/parity/mcp-node/stdio.json' with { type: 'json' }

describe('MCP stdio TypeScript recording', () => {
  it.each(fixture.commands)('validates command $command', ({ command, error }) => {
    const create = () => createMcpStdioClient({ command, serverName: 'stdio-parity' })
    if (error === null) expect(create).not.toThrow()
    else expect(create).toThrow(expect.objectContaining(error))
  })

  it.each(fixture.failures)('wraps a failure ending in $failureStatus', async ({ failureStatus, stage, evidence }) => {
    const cause = new Error('synthetic failure')
    const cleanup = new Error('cleanup marker')
    const close = vi.spyOn(McpClientConnection.prototype, 'closeWithReport')
      .mockResolvedValue(cleanup as never)
    const connect = vi.spyOn(McpClientConnection.prototype, 'connect').mockRejectedValue(cause)
    const state = vi.spyOn(McpClientConnection.prototype, 'state', 'get')
      .mockReturnValue({ status: failureStatus } as never)
    try {
      const result = await connectMcpStdio({ command: 'fixture-command', serverName: 'stdio-parity' })
        .catch((error: unknown) => error)
      expect(result).toBeInstanceOf(McpConnectionError)
      expect(result).toMatchObject({ stage, code: evidence.code, failure: evidence })
      expect((result as McpConnectionError).cause).toBe(cause)
      expect((result as McpConnectionError).cleanup).toBe(cleanup)
      expect(close).toHaveBeenCalledOnce()
    } finally {
      state.mockRestore()
      connect.mockRestore()
      close.mockRestore()
    }
  })
})
