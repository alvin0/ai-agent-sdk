import { InMemoryTransport } from '@modelcontextprotocol/client'
import { ToolCallId, createOperationId } from '@alvin0/ai-agent-sdk-core'
import { dispatchToolCall } from '@alvin0/ai-agent-sdk-core/agent'
import { ToolRegistry, defineTool } from '@alvin0/ai-agent-sdk-core/tools'
import { DecisionAdapter, type DecisionRequest } from '@alvin0/ai-agent-sdk-decision-adapter'
import { McpClientConnection } from '@alvin0/ai-agent-sdk-mcp/client'
import { createSdkMcpServer } from '@alvin0/ai-agent-sdk-mcp/server'
import { expect, it, vi } from 'vitest'

it('retains exact UTF-16 targets and dispatches a prepared decision with its original context', async () => {
  const adapter = new class extends DecisionAdapter {
    override evaluate = vi.fn(async (request: DecisionRequest) => ({ model: request.model, answers: {} }))
  }()
  const provider = 'provider-\ud800'
  const context = { agentId: 'offline-agent' }
  const prepared = await adapter.prepareDecisionCall(provider, 'gpt-6-luna', undefined, context)
  const request = {
    get provider() {
      expect(createOperationId()).toMatch(/^[0-9a-f]{32}$/)
      return provider
    },
    model: 'gpt-6-luna', state: 'fixture', questions: {},
  }
  await expect(prepared.evaluate(request)).resolves.toEqual({ model: 'gpt-6-luna', answers: {} })
  expect(adapter.evaluate).toHaveBeenCalledExactlyOnceWith(request, context)
  const invalid = { ...request, provider: 'provider-\ud801' }
  await expect(Promise.resolve().then(() => prepared.evaluate(invalid))).rejects.toMatchObject({
    code: 'INVALID_REQUEST',
    message: 'Prepared decision target does not match request',
  })
  expect(adapter.evaluate).toHaveBeenCalledTimes(1)
})

it('binds argument and invocation context positions for simultaneous remote tool calls', async () => {
  const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair()
  const tools = new ToolRegistry()
  tools.register(defineTool<{ value: number }>({
    name: 'echo', description: 'Echo an offline argument.',
    parameters: { type: 'object', properties: { value: { type: 'number' } }, required: ['value'] },
    execute: input => input,
  }))
  const server = createSdkMcpServer({ name: 'fixture', version: '1.0.0', tools })
  const connection = new McpClientConnection({ serverName: 'fixture', reconnect: false }, () => clientTransport)
  try {
    await server.connect(serverTransport)
    await connection.connect()
    const replies = await Promise.all([17, 49].map(value => dispatchToolCall({
      catalog: connection.tools,
      call: {
        callId: ToolCallId('fixture-' + value),
        toolName: 'mcp__fixture__echo',
        rawArguments: JSON.stringify({ value }),
      },
      position: { turn: 1, step: 1 },
      signal: new AbortController().signal,
    })))
    expect(replies.map(reply => reply.isError)).toEqual([false, false])
    expect(replies.map(reply => reply.content)).toEqual([
      expect.arrayContaining([expect.objectContaining({ type: 'text', text: expect.stringContaining('17') })]),
      expect.arrayContaining([expect.objectContaining({ type: 'text', text: expect.stringContaining('49') })]),
    ])
  } finally {
    await connection.close()
    await server.close()
  }
})
