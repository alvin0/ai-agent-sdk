import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import {
  A2A_PROTOCOL_VERSION, ServerCallContext, createAgentCardFromDefinition, createDefinedAgentA2AServer,
  JsonRpcTransportHandler,
} from '@alvin0/ai-agent-sdk-a2a/server'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_streaming.json')
const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => { resolve = done })
  return { resolve, promise }
}

class Fake extends ModelAdapter {
  readonly calls: unknown[] = []
  readonly started = deferred<void>()
  readonly resume = deferred<void>()
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    this.started.resolve()
    this.calls.push(options.messages.at(-1)?.content)
    await this.resume.promise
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

function stable(data: unknown) {
  return JSON.parse(JSON.stringify(data, (name, v) => {
    if (name === 'messageId' && v !== 'm1') return 'REPLY'
    if (name === 'timestamp') return 'at'
    if (['id', 'taskId', 'artifactId'].includes(name) && typeof v === 'string') return 'ID'
    return v
  }))
}

const parts = [
  { text: 'hello' }, { data: { x: 2 }, mediaType: 'application/json' },
  { url: 'https://example.invalid/info', mediaType: 'text/csv' },
  { raw: 'QQ==', mediaType: 'application/octet-stream' },
]

function configured(mode: string) {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const errors: string[] = []
  const evidence: unknown[] = []
  const capture = (_: string, fields?: Readonly<Record<string, unknown>>) => {
    if (fields?.integrationFamily === 'a2a-server') {
      evidence.push([fields.integrationOperation, fields.kind, fields.status ?? null, fields.errorCode ?? null])
    }
  }
  const logger = {
    child() { return this }, trace: capture, debug: capture, info: capture,
    warn: capture, error: capture, fatal: capture,
  }
  const blocked = () => new Promise<never>(() => {})
  const loading = mode === 'owner' || mode === 'factory'
  const server = createDefinedAgentA2AServer({
    agent: definition, agentCard: card, registry, logger, requireAuthenticated: true, exposeInternalErrors: true,
    taskTimeoutMs: mode === 'deadline' || loading ? 35 : 5_000,
    ...(mode === 'owner' ? { sessionOwner: blocked } : {}),
    ...(mode === 'factory' ? { createSession: blocked } : {}),
    onError: (e, context) => {
      if (loading) errors.push(context.contextId)
      errors.push(e instanceof Error ? e.message : String(e))
    },
  })
  return { adapter, server, errors, evidence }
}

async function drain(iterator: AsyncIterator<unknown>, events: unknown[]) {
  for (;;) {
    const next = await iterator.next()
    if (next.done) return
    events.push(stable(next.value))
  }
}

async function serve(mode: string) {
  const { adapter, server, errors, evidence } = configured(mode)
  const owner = mode === 'denied'
    ? new ServerCallContext({ requestedVersion: A2A_PROTOCOL_VERSION }) : context('org', 'worker')
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const call = (method: string, params: object) => handler.handle({ jsonrpc: '2.0', id: 3, method, params }, owner)
  try {
    const message = { messageId: 'm1', contextId: 'ctx', role: 'ROLE_USER', parts }
    const events = await call('SendStreamingMessage', { message })
    const it = (events as AsyncIterable<unknown>)[Symbol.asyncIterator]()
    const first = await it.next()
    const all = [stable(first.value)]
    const extra: unknown[] = []
    if (mode === 'success') {
      const id = JSON.parse(JSON.stringify(first.value)).result.task.id
      all.push(stable((await it.next()).value))
      await adapter.started.promise
      const sub = await call('SubscribeToTask', { id })
      const iterator = (sub as AsyncIterable<unknown>)[Symbol.asyncIterator]()
      const pending = iterator.next()
      extra.push(stable((await pending).value))
      adapter.resume.resolve()
      await drain(iterator, extra)
    }
    await drain(it, all)
    return { all, extra, errors, evidence, calls: adapter.calls }
  } finally {
    adapter.resume.resolve()
    await server.executor.disposeWithReport()
  }
}

async function cancellation() {
  const { adapter, server, evidence } = configured('success')
  const owner = context('org', 'worker')
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const call = (method: string, params: object) => handler.handle({ jsonrpc: '2.0', id: 3, method, params }, owner)
  try {
    const message = { messageId: 'm1', contextId: 'ctx', role: 'ROLE_USER', parts }
    const events = await call('SendStreamingMessage', { message })
    const iterator = (events as AsyncIterable<unknown>)[Symbol.asyncIterator]()
    const id = JSON.parse(JSON.stringify((await iterator.next()).value)).result.task.id
    await adapter.started.promise
    const response = stable(await call('CancelTask', { id }))
    adapter.resume.resolve()
    await drain(iterator, [])
    return {
      state: response.result.status.state,
      evidence: evidence.filter(row => Array.isArray(row) && row[0] === 'cancel'),
    }
  } finally {
    adapter.resume.resolve()
    await server.executor.disposeWithReport()
  }
}

async function teardown() {
  const adapter = new Fake()
  adapter.resume.resolve()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const entered = deferred<void>()
  const release = deferred<void>()
  const server = createDefinedAgentA2AServer({
    agent: definition, agentCard: card, registry, maxOutputBytes: 1, disposeTimeoutMs: 25,
    async onError() { entered.resolve(); await release.promise },
  })
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const message = { messageId: 'm1', contextId: 'ctx', role: 'ROLE_USER', parts }
  const reply = handler.handle({ jsonrpc: '2.0', id: 3, method: 'SendMessage', params: { message } },
    context('org', 'worker'))
  try {
    await entered.promise
    return [await server.executor.disposeWithReport(), await server.executor.disposeWithReport()]
  } finally {
    release.resolve()
    await reply
  }
}

it('checks streaming, subscriptions, attachments, deadlines and rejected callers', async () => {
  const report = {
    card: createAgentCardFromDefinition(definition, {
      url: baseUrl + '/rpc', requireHttps: true, documentationUrl: baseUrl + '/docs', tags: ['echo'],
      examples: ['hello'], provider: { organization: 'Example', url: baseUrl }, version: '1.2.3',
    }), owner: await serve('owner'), factory: await serve('factory'),
    teardown: await teardown(), cancellation: await cancellation(), parts, success: await serve('success'),
    denied: await serve('denied'), deadline: await serve('deadline'),
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it("keeps the numeric data a peer sent when projecting it to the agent", async () => {
  const { adapter, server } = configured("success")
  const { data, calls } = JSON.parse(readFileSync(join(dirname(fixture), "companion_numbers.json"), "utf8"))
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const message = { messageId: "m1", contextId: "ctx", role: "ROLE_USER", parts: [{ data }] }
  try {
    adapter.resume.resolve()
    const stream = await handler.handle({
      jsonrpc: "2.0", id: 3, method: "SendStreamingMessage", params: { message },
    }, context("org", "worker"))
    await drain((stream as AsyncIterable<unknown>)[Symbol.asyncIterator](), [])
    expect(adapter.calls).toEqual(calls)
  } finally {
    await server.executor.disposeWithReport()
  }
})
