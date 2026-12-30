import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import {
  A2A_PROTOCOL_VERSION, ServerCallContext, createAgentCardFromDefinition, createDefinedAgentA2AServer,
  AgentEvent, DefaultRequestHandler, InMemoryTaskStore, JsonRpcTransportHandler, Role, TaskState,
} from '@alvin0/ai-agent-sdk-a2a/server'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_protocol.json')
const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { resolve, promise }
}

class Fake extends ModelAdapter {
  readonly calls: string[][] = []
  stall = false
  readonly resume = deferred<void>()
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    await this.resume.promise
    this.calls.push(options.messages.flatMap(m => m.content.flatMap(c => c.type === 'text' ? [c.text] : [])))
    if (this.stall && this.calls.length === 2) {
      yield { type: 'text-delta', index: 0, text: 'interrupted output' }
      await new Promise<void>(resolve => {
        if (options.signal?.aborted) resolve()
        else options.signal?.addEventListener('abort', () => resolve(), { once: true })
      })
      return
    }
    const text = this.stall ? 'ok' : 'echo ' + this.calls.length
    yield { type: 'text-delta', index: 0, text }
    yield { type: 'block-end', index: 0, block: { type: 'text', text } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
  override async resolveModel(provider: string, model: string): Promise<ResolvedModelInfo> {
    const effort = ReasoningEffortId('medium')
    return { provider, id: model, name: model,
      reasoning: { efforts: [{ id: effort, name: 'medium' }] } }
  }
}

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
const config = { historyLength: 1, acceptedOutputModes: ['audio/mpeg'] }
const send = (options: object = {}) => packet('SendMessage', { message, ...options })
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

async function failures(call: Caller) {
  const requests = [
    '{', null, {}, { ...packet('SendMessage', {}), id: false }, { ...packet('GetTask', {}), jsonrpc: '1.0' },
    { jsonrpc: '2.0', method: 'GetTask', params: {} }, packet('GetTask', []), packet('GetTask', { '': 'bad' }),
    packet('Unknown', {}), packet('SendMessage', {}), packet('SendMessage', { message: {} }),
    packet('SendMessage', { message: { ...message, taskId: 'absent' } }),
    packet('SubscribeToTask', { id: 'absent' }), packet('GetExtendedAgentCard', {}),
    packet('ListTasks', { pageSize: 0 }), packet('ListTasks', { pageSize: 101 }),
    packet('ListTasks', { statusTimestampAfter: 'bogus' }), packet('ListTasks', { pageToken: 'bogus' }),
    ...['CreateTaskPushNotificationConfig', 'GetTaskPushNotificationConfig',
      'DeleteTaskPushNotificationConfig', 'ListTaskPushNotificationConfigs'].map(method => packet(method, {})),
  ]
  const errors = []
  for (const request of requests) errors.push({ request, reply: await call(request) })
  return errors
}

function snapshot(value: unknown) {
  return JSON.parse(JSON.stringify(value))
}
function normalize(value: unknown) {
  return JSON.parse(JSON.stringify(value, (name, item) => {
    if (name === 'messageId' && item !== 'm') return 'REPLY'
    if (name === 'timestamp') return 'at'
    if (['id', 'taskId', 'artifactId'].includes(name) && typeof item === 'string' && item !== 'q') return 'ID'
    if (name === 'nextPageToken' && item) return 'cursor'
    if (typeof item === 'string') return item.replace(/[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}/gu, 'ID')
    return item
  }))
}
async function queries(call: Caller) {
  const first = snapshot(await call(send({ configuration: config, tenant: 'org' })))
  // Separate the two task timestamps so a random id never breaks a paging tie.
  await new Promise<void>(done => setTimeout(done, 2))
  const id = first.result.task.id
  const tenant = 'org'
  const params = { id, tenant }
  const before = [
    first, await call(packet('GetTask', { id })),
    await call(packet('GetTask', { ...params, historyLength: 0 })),
    await call(packet('GetTask', { ...params, historyLength: 1 })),
    await call(packet('CancelTask', params)), await call(packet('SubscribeToTask', params)),
    await call(send({ tenant, message: { ...message, taskId: id } })),
    await call(send({ tenant, configuration: { historyLength: 0 } })),
  ]
  const list = (options: object) => call(packet('ListTasks', { tenant, historyLength: 0, ...options }))
  const page = snapshot(await list({ pageSize: 1 }))
  const after = [
    page, await list({ pageToken: page.result.nextPageToken, pageSize: 1, includeArtifacts: true }),
    await list({ pageToken: Buffer.from('2000-01-01T00:00:00.000Z|unknown').toString('base64') }),
    await list({ contextId: 'other' }), await list({ status: 'TASK_STATE_FAILED' }),
    await list({ statusTimestampAfter: '2100-01-01T00:00:00Z' }),
  ]
  return normalize({ before, after })
}

async function custom() {
  const calls: unknown[] = []
  const handler = new DefaultRequestHandler(card, new InMemoryTaskStore(), {
    async execute(ctx, out) {
      const { contextId, taskId, request, context } = ctx
      if (contextId === 'direct') {
        out.publish(AgentEvent.message({
          ...ctx.userMessage, messageId: 'reply', contextId, role: Role.ROLE_AGENT, taskId: '',
        }))
        out.finished()
        return
      }
      calls.push([context.tenant, contextId, request.configuration?.acceptedOutputModes, ctx.userMessage.messageId])
      const status = { message: undefined, timestamp: undefined }
      out.publish(AgentEvent.task({
        id: taskId, contextId, artifacts: [], history: [], metadata: undefined,
        status: { ...status, state: TaskState.TASK_STATE_SUBMITTED },
      }))
      out.publish(AgentEvent.statusUpdate({
        taskId, contextId, metadata: undefined,
        status: { ...status, state: TaskState.TASK_STATE_COMPLETED },
      }))
      out.finished()
    },
    async cancelTask() { calls.push('cancel') },
  })
  const call = caller(new JsonRpcTransportHandler(handler))
  await call(send({ configuration: config, tenant: 'org' }))
  const direct = await call(send({ message: { ...message, contextId: 'direct' } }))
  return { calls, direct }
}
async function continuation() {
  const prior: unknown[] = []
  const handler = new DefaultRequestHandler(card, new InMemoryTaskStore(), {
    async execute(ctx, out) {
      const { contextId, taskId, task } = ctx
      if (contextId === 'failure') throw new Error('fixture executor refused work')
      prior.push([task?.status?.state ?? null, ctx.userMessage.messageId, task?.contextId ?? contextId])
      const status = { message: undefined, timestamp: undefined }
      const state = task ? TaskState.TASK_STATE_COMPLETED : TaskState.TASK_STATE_INPUT_REQUIRED
      out.publish(AgentEvent.task({
        id: taskId, contextId, artifacts: [], history: [], metadata: undefined,
        status: { ...status, state: TaskState.TASK_STATE_SUBMITTED },
      }))
      out.publish(AgentEvent.statusUpdate({ taskId, contextId, metadata: undefined, status: { ...status, state } }))
      out.finished()
    },
    async cancelTask() { prior.push('cancel') },
  })
  const call = caller(new JsonRpcTransportHandler(handler))
  const first = snapshot(await call(send({}))).result.task
  const next = { ...message, taskId: first.id, messageId: 'more' }
  const second = snapshot(await call(send({ message: next }))).result.task
  const failure = snapshot(await call(send({ message: { ...message, contextId: 'failure' } }))).result.task
  return { prior, same: first.id === second.id, states: [first, second, failure].map(task => task.status.state),
    message: failure.status.message.parts[0].text }
}

async function recovery() {
  const adapter = new Fake()
  adapter.stall = true
  adapter.resume.resolve()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry, taskTimeoutMs: 500 })
  const call = caller(new JsonRpcTransportHandler(server.requestHandler))
  const states = []
  try {
    for (const text of ['first', 'expire', 'next']) {
      const value = await call(send({ message: { ...message, messageId: text, parts: [{ text }] } }))
      states.push(snapshot(value).result.task.status.state)
      if (text === 'expire') await new Promise<void>(done => setImmediate(done))
    }
    return { states, calls: adapter.calls.map(row => row.filter(t => !t.startsWith('<task-memory>'))) }
  } finally {
    await server.executor.disposeWithReport()
  }
}

async function observe() {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry })
  const capabilities = { streaming: false, extensions: [], extendedAgentCard: false, pushNotifications: false }
  const disabled = { ...card, capabilities }
  const off = createDefinedAgentA2AServer({ agent: definition, agentCard: disabled, registry })
  const call = caller(new JsonRpcTransportHandler(server.requestHandler))
  const refused = caller(new JsonRpcTransportHandler(off.requestHandler))
  try {
    const early = await call(send({
      message: { ...message, contextId: 'early' }, configuration: { returnImmediately: true },
    }))
    adapter.resume.resolve()
    const errors = await failures(call)
    const methods = await queries(call)
    const streaming = await refused(packet('SendStreamingMessage', { message }))
    const calls = adapter.calls.map(row => row.filter(t => !t.startsWith('<task-memory>')))
    return { early: normalize(early), errors, methods, streaming, calls,
      custom: await custom(), recovery: await recovery(), continuation: await continuation() }
  } finally {
    adapter.resume.resolve()
    await server.executor.disposeWithReport()
    await off.executor.disposeWithReport()
  }
}
it('records RPC envelopes, method refusals, scoped retrieval and pagination', async () => {
  const observed = await observe()
  expect(observed).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
