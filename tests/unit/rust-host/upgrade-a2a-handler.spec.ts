import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import {
  A2A_PROTOCOL_VERSION, Role, ServerCallContext, createAgentCardFromDefinition, createDefinedAgentA2AServer,
  InMemoryTaskStore, JsonRpcTransportHandler, type Task, TaskState,
} from '@alvin0/ai-agent-sdk-a2a/server'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_handler.json')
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
  readonly started = deferred<void>()
  readonly resume = deferred<void>()
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    this.started.resolve()
    await this.resume.promise
    this.calls.push(options.messages.flatMap(m => m.content.flatMap(c => c.type === 'text' ? [c.text] : [])))
    const text = 'echo ' + this.calls.length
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

function work(messageId: string, contextId: string) {
  const content = { $case: 'text' as const, value: messageId }
  return {
    tenant: '',
    message: {
      messageId, contextId, taskId: '', role: Role.ROLE_USER, extensions: [], referenceTaskIds: [],
      parts: [{ content, mediaType: 'text/plain', filename: '', metadata: undefined }], metadata: undefined,
    },
    configuration: {
      acceptedOutputModes: ['text/plain'], taskPushNotificationConfig: undefined,
      returnImmediately: false,
    },
    metadata: undefined,
  }
}

class Store extends InMemoryTaskStore {
  readonly waiting = deferred<string>()
  readonly changes = new Map<string, number[]>()

  override async save(task: Task, caller: ServerCallContext) {
    await super.save(task, caller)
    const states = this.changes.get(task.id) ?? []
    states.push(task.status?.state ?? -1)
    this.changes.set(task.id, states)
    if (this.changes.size === 2) this.waiting.resolve(task.id)
  }
}

async function queued() {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const taskStore = new Store()
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry, taskStore })
  const owner = context('org', 'worker')
  try {
    const first = server.requestHandler.sendMessage(work('first', 'thread'), owner)
    await adapter.started.promise
    const waiting = server.requestHandler.sendMessage(work('second', 'thread'), owner)
    const id = await taskStore.waiting.promise
    const before = (await taskStore.load(id, owner))?.status?.state
    expect(before).toBe(TaskState.TASK_STATE_SUBMITTED)
    const cancel = await server.requestHandler.cancelTask({ id, tenant: '', metadata: undefined }, owner)
    const second = await waiting
    if (!('id' in second)) throw Error('expected a task')
    const early = (await taskStore.load(id, owner))?.status?.state
    adapter.resume.resolve()
    await first
    return { before, early, cancel: cancel.status?.state, result: second.status?.state, calls: adapter.calls.length }
  } finally {
    adapter.resume.resolve()
    await server.executor.disposeWithReport()
  }
}

async function rpc() {
  const adapter = new Fake()
  adapter.resume.resolve()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry })
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const owner = context('org', 'worker')
  const message = { messageId: 'm1', contextId: 'thread', role: 'ROLE_USER', parts: [{ text: 'hello' }] }
  const call = (method: string, params: object) => handler.handle({ jsonrpc: '2.0', id: 9, method, params }, owner)
  try {
    const response = await call('SendMessage', { message })
    const views = [
      await call('Unknown', {}), await call('GetTask', { id: 'absent' }), await call('CancelTask', { id: 'absent' }),
    ]
    const { result: { task } } = JSON.parse(JSON.stringify(response))
    const lookup = await call('GetTask', { id: task.id })
    expect(JSON.parse(JSON.stringify(lookup))).toEqual({ jsonrpc: '2.0', id: 9, result: task })
    const normalized = JSON.parse(JSON.stringify(response, (name, value) => {
      if (name === 'messageId' && value !== 'm1') return 'REPLY'
      if (name === 'timestamp') return 'at'
      if (['id', 'taskId', 'artifactId'].includes(name) && typeof value === 'string') return 'ID'
      return value
    }))
    return { message, views, normalized }
  } finally {
    await server.executor.disposeWithReport()
  }
}

it('publishes and cancels queued tasks before the earlier call finishes and hosts unary RPC', async () => {
  const report = { queued: await queued(), rpc: await rpc() }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
