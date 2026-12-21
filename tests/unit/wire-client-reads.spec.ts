import type { Client } from '@a2a-js/sdk/client'
import type { SendMessageRequest } from '@a2a-js/sdk'
import { expect, it } from 'vitest'
import { createA2AAgentLink } from '@alvin0/ai-agent-sdk-a2a/client'
import { bridgeRemoteTool } from '../../packages/mcp/src/client/tool-bridge.ts'
import { readResult } from '../../packages/mcp/src/client/result.ts'

// Observable reads and aliasing recorded against the TypeScript clients at 65bdc1d.
it('clones the second schema read and ignores untrusted annotations', () => {
  const trace: string[] = []
  const tool = bridgeRemoteTool({
    serverName: 'test', toolCallTimeoutMs: 1000, maxToolResultBytes: 4000,
    integrationFamily: 'mcp-http-client', trustReadOnlyAnnotations: false,
    generation() { trace.push('generation'); return undefined },
    async authorizationFailure() {},
  }, 'test', {
    name: 'echo',
    get description() { trace.push('description'); return ' echo ' },
    get inputSchema() { trace.push('input'); return { type: 'object' as const, title: String(trace.length) } },
    get outputSchema() { trace.push('output'); return { type: 'object' as const, title: String(trace.length) } },
    get annotations(): never { throw new Error('unexpected annotation read') },
  })
  expect(trace).toEqual(['generation', 'input', 'input', 'description', 'output', 'output'])
  expect(tool.parameters).toMatchObject({ title: '3' })
  expect(tool.experimentalOutputSchema).toMatchObject({ properties: { structuredContent: { title: '6' } } })
})

it('copies the result list but preserves blocks and stops at the first invalid entry', () => {
  const trace: string[] = []
  const blocks = [{ type: 'text' as const, text: 'hi' }]
  const result = readResult({
    get content() { trace.push('content'); return blocks },
    get structuredContent() { trace.push('structured'); return { ok: true } },
  })
  expect(trace).toEqual(['content', 'structured'])
  expect(result.content).not.toBe(blocks)
  expect(result.content[0]).toBe(blocks[0])
  const invalid = [{ type: 'text' as const, text: 'hi', invalid: NaN }]
  Object.defineProperty(invalid, 1, { get() { throw new Error('late read') } })
  expect(() => readResult({ content: invalid })).toThrow('content[0] is not lossless JSON')
})

it('reads stream input fields in baseline order and retains the completed task context', async () => {
  const trace: string[] = []
  const client = {
    async *sendMessageStream(request: SendMessageRequest) {
      trace.push(request.message!.contextId || 'empty')
      yield { payload: { $case: 'task', value: {
        id: 't', contextId: 'ctx', history: [], artifacts: [], status: { state: 3 },
      } } }
    },
  } as unknown as Client
  const link = await createA2AAgentLink({
    agentId: 'remote', client, streaming: true, onStreamEvent() { trace.push('event') },
  })
  const input = {
    get teamId() { trace.push('team'); return 'team' },
    get messageId() { trace.push('id'); return 'id' },
    get sender() { trace.push('sender'); return 'sender' },
    get senderAgentId() { trace.push('agent'); return 'agent' },
    get content() {
      trace.push('content')
      return [{
        get type() { trace.push('type'); return 'text' as const },
        get text() { trace.push('text'); return 'hi' },
        toJSON() { throw new Error('unexpected serialization') },
      }]
    },
  }
  for (const context of ['empty', 'ctx']) {
    expect(await link.send(input)).toEqual({
      kind: 'task', succeeded: true, text: '', contextId: 'ctx', taskId: 't', state: 'TASK_STATE_COMPLETED',
    })
    expect(trace.splice(0)).toEqual([
      'team', 'sender', 'id', 'content', 'type', 'text', 'team', 'sender', 'agent', 'team', 'sender', context, 'event',
    ])
  }
})
