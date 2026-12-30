import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createA2AAgentLink } from '@alvin0/ai-agent-sdk-a2a/client'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import {
  A2A_PROTOCOL_VERSION, Role, ServerCallContext, createAgentCardFromDefinition, createDefinedAgentA2AServer,
} from '@alvin0/ai-agent-sdk-a2a/server'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_peers.json')
const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })

const message = {
  messageId: 'reply', role: 'ROLE_AGENT', contextId: 'thread',
  parts: [{ text: 'received', mediaType: 'text/plain' }],
}
const task = {
  id: 'finished', contextId: 'thread', status: { state: 'TASK_STATE_COMPLETED' },
  artifacts: [{ artifactId: 'part', parts: [{ text: 'complete', mediaType: 'text/plain' }] }],
}

async function clientCases() {
  const calls: unknown[] = []
  let replies = 0
  const link = await createA2AAgentLink({
    baseUrl, streaming: false, historyLength: 3, allowedOrigins: [baseUrl],
    async fetch(input, init) {
      const request = new Request(input, init)
      const { url, method } = request
      if (method === 'GET') {
        calls.push({ url, method })
        return Response.json(card)
      }
      const body = await request.json() as { id: number }
      const headers = Object.fromEntries(request.headers.entries())
      calls.push({ url, method, headers, body: { ...body, id: typeof body.id } })
      const result = replies++ === 0 ? { message } : { task }
      return Response.json({ jsonrpc: '2.0', id: body.id, result })
    },
  })
  const results = []
  for (const messageId of ['m1', 'm2']) {
    results.push(await link.send({
      teamId: 'team', sender: 'lead', senderAgentId: 'lead', messageId,
      content: [{ type: 'text', text: 'job ' + messageId }],
    }))
  }
  return { agentId: link.agentId, calls, results }
}

class Fake extends ModelAdapter {
  readonly calls: string[][] = []
  readonly sources: unknown[] = []
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
    this.sources.push(options.messages.at(-1)?.source)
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

async function serverCases() {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry })
  const owner = context('org', 'worker')
  const tasks = []
  const sources = []
  let thread = ''
  try {
    for (const id of ['request1', 'request2']) {
      const result = await server.requestHandler.sendMessage(work(id, thread), owner)
      if (!('id' in result)) throw new Error('expected task')
      thread = result.contextId
      const source = JSON.stringify(adapter.sources.at(-1)) ?? 'null'
      sources.push(JSON.parse(source.replace(thread, 'THREAD').replace(result.id, 'TASK')))
      const contexts = [owner, context('org', 'other'), context('different', 'worker')]
      const visible = await Promise.all(contexts.map(async caller => !!await server.taskStore.load(result.id, caller)))
      tasks.push({ state: result.status?.state, parts: result.artifacts.flatMap(item => item.parts), visible })
    }
    return { tasks, calls: adapter.calls, sources }
  } finally { await server.executor.disposeWithReport() }
}

async function addresses() {
  const paths: string[] = []
  for (const [base, cardPath] of [['/agents/a/'], ['/agents/a'], ['/agents/a/', 'custom/card.json']] as const) {
    await createA2AAgentLink({
      baseUrl: baseUrl + base, streaming: false, ...(cardPath ? { cardPath } : {}),
      async fetch(input, init) {
        paths.push(new URL(new Request(input, init).url).pathname)
        return Response.json(card)
      },
    })
  }
  return paths
}

async function limited(maxInputBytes: number, maxOutputBytes: number) {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const errors: string[] = []
  const server = createDefinedAgentA2AServer({
    agent: definition, agentCard: card, registry, maxInputBytes, maxOutputBytes,
    onError(error) { errors.push(error instanceof Error ? error.message : 'unknown') },
  })
  try {
    const result = await server.requestHandler.sendMessage(work('request', 'context'), context('org', 'worker'))
    if (!('id' in result)) throw new Error('expected task')
    return { state: result.status?.state, errors, calls: adapter.calls.length }
  } finally { await server.executor.disposeWithReport() }
}

it('compares A2A discovery, unary request metadata, message and completed task', async () => {
  const limits = [await limited(1, 1000), await limited(1000, 3), await limited(1000, 6)]
  const report = { card, client: await clientCases(), server: await serverCases(),
    addresses: await addresses(), limits }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
