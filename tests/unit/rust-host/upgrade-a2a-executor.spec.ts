import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import {
  A2A_PROTOCOL_VERSION, ServerCallContext, createAgentCardFromDefinition,
  AgentEvent, DefaultRequestHandler, InMemoryTaskStore, JsonRpcTransportHandler, Role, TaskState,
} from '@alvin0/ai-agent-sdk-a2a/server'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_executor.json')
const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })

function context(tenant: string, userName: string) {
  return new ServerCallContext({
    requestedVersion: A2A_PROTOCOL_VERSION, tenant, user: { isAuthenticated: true, userName },
  })
}

const message = { messageId: 'm', contextId: 'thread', role: 'ROLE_USER', parts: [{ text: 'hello' }] }
function packet(method: string, params: unknown) {
  return { jsonrpc: '2.0', id: 'q', method, params }
}
const owner = context('', 'worker')
type Caller = (request: unknown) => Promise<unknown>
function caller(handler: JsonRpcTransportHandler): Caller {
  return async request => {
    const value = await handler.handle(request as Record<string, unknown>, owner)
    if (!(Symbol.asyncIterator in value)) return value
    try {
      const events = []
      for await (const event of value) events.push(event)
      return events
    } catch (error) {
      return { jsonrpc: '2.0', id: 'q', error: JsonRpcTransportHandler.mapToJSONRPCError(error) }
    }
  }
}

function text(value: string) {
  return { content: { $case: 'text' as const, value }, mediaType: 'text/plain', filename: '', metadata: undefined }
}

function fixtureServer(mode: string) {
  const handler = new DefaultRequestHandler(card, new InMemoryTaskStore(), {
    async execute(ctx, out) {
      const { taskId, contextId } = ctx
      if (mode === 'empty') { out.finished(); return }
      const status = { message: undefined, timestamp: undefined }
      out.publish(AgentEvent.task({
        id: taskId, contextId, history: [], artifacts: [], metadata: undefined,
        status: { ...status, state: TaskState.TASK_STATE_SUBMITTED },
      }))
      const update = { ...ctx.userMessage, messageId: 'notice', contextId, taskId, role: Role.ROLE_AGENT,
        parts: [text('preparing')] }
      out.publish(AgentEvent.statusUpdate({
        taskId, contextId, metadata: undefined,
        status: { ...status, state: TaskState.TASK_STATE_WORKING, message: update },
      }))
      if (mode === 'final' || mode === 'paused') {
        const state = mode === 'paused' ? TaskState.TASK_STATE_INPUT_REQUIRED : TaskState.TASK_STATE_COMPLETED
        out.publish(AgentEvent.statusUpdate({
          taskId, contextId, metadata: undefined,
          status: { ...status, state, message: { ...update, parts: [text('repeated')] } },
        }))
        artifact('late', 'ignored', false, true)
        out.publish(AgentEvent.statusUpdate({
          taskId, contextId, metadata: undefined, status: { ...status, state: TaskState.TASK_STATE_WORKING },
        }))
        out.finished()
        return
      }
      if (mode === 'working') { out.finished(); return }
      function artifact(artifactId: string, value: string, append: boolean, lastChunk: boolean) {
        out.publish(AgentEvent.artifactUpdate({
          taskId, contextId, append, lastChunk, metadata: undefined,
          artifact: {
            artifactId, name: artifactId, description: 'progress', parts: [text(value)],
            metadata: undefined, extensions: [],
          },
        }))
      }
      artifact('doc', 'hello', false, false)
      artifact('image', 'other', false, true)
      artifact('doc', ' there', true, true)
      out.publish(AgentEvent.statusUpdate({
        taskId, contextId, metadata: undefined, status: { ...status, state: TaskState.TASK_STATE_COMPLETED },
      }))
      out.finished()
    },
    async cancelTask() {},
  })
  return caller(new JsonRpcTransportHandler(handler))
}

async function scenario(mode: string) {
  const call = fixtureServer(mode)
  const reply = await call(packet('SendMessage', { message }))
  const stream = await call(packet('SendStreamingMessage', { message }))
  return JSON.parse(JSON.stringify({ reply, stream }, (key, value) => {
    if (key === 'id' && typeof value === 'string' && value !== 'q') return 'TASK'
    if (key === 'taskId') return 'TASK'
    if (key === 'timestamp') return 'AT'
    return value
  }))
}

it('keeps nonterminal output, ordered artifact fragments and status messages', async () => {
  const report = {
    empty: await scenario('empty'), working: await scenario('working'), artifacts: await scenario('artifacts'),
    final: await scenario('final'), paused: await scenario('paused'),
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
