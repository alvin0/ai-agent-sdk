import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createA2AAgentLink, type SendMessageRequest } from '@alvin0/ai-agent-sdk-a2a/client'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { GenerateOptions, JsonObject, JsonValue, ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import {
  A2A_PROTOCOL_VERSION, JsonRpcTransportHandler, Role, ServerCallContext,
  createAgentCardFromDefinition, createDefinedAgentA2AServer,
} from '@alvin0/ai-agent-sdk-a2a/server'

const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'gpt-6-luna', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })


class Fake extends ModelAdapter {
  readonly calls: string[][] = []
  async * stream(options: GenerateOptions): AsyncIterable<StreamChunk> {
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

function work(messageId: string, contextId: string): SendMessageRequest {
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

function tree(depth: number): JsonObject {
  let nested: JsonValue = 7
  for (let i = 0; i < depth; i++) nested = [nested]
  return { nested }
}

function request(data: JsonObject, metadata: boolean) {
  const input = work('question', 'thread')
  const message = input.message!
  if (metadata) message.metadata = data
  else message.parts.push({
    content: { $case: 'data', value: data }, mediaType: 'application/json', filename: '', metadata: undefined,
  })
  return input
}

async function serverCase(data: JsonObject, metadata: boolean) {
  const adapter = new Fake()
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], adapter)
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard: card, registry })
  try {
    const owner = context('org', 'worker')
    const reply = await server.requestHandler.sendMessage(request(data, metadata), owner)
    if (!('id' in reply)) throw new Error('expected a task')
    const received = adapter.calls[0]?.join('')
    const observed = [reply.status?.state, adapter.calls.length, received?.includes(JSON.stringify(data)) ?? false]
    if (metadata) {
      reply.metadata = data
    } else {
      reply.artifacts.push({ artifactId: 'a', name: '', description: '', extensions: [], metadata: undefined,
        parts: request(data, false).message!.parts.slice(1) })
    }
    await server.taskStore.save(reply, owner)
    const handler = new JsonRpcTransportHandler(server.requestHandler)
    const task = await handler.handle({ jsonrpc: '2.0', id: 9, method: 'GetTask', params: { id: reply.id } }, owner)
    return [...observed, JSON.stringify(task).includes(JSON.stringify(data))]
  } finally { await server.executor.disposeWithReport() }
}

function reply(field: string, data: JsonObject) {
  const parts: unknown[] = [{ text: 'received', mediaType: 'text/plain' }]
  if (field === 'answer') parts.push({ data, mediaType: 'application/json' })
  const metadata = field === 'metadata' ? data : undefined
  if (field === 'artifact') {
    parts.push({ data, mediaType: 'application/json' })
    return { task: {
      id: 'finished', contextId: 'thread', status: { state: 'TASK_STATE_COMPLETED' },
      artifacts: [{ artifactId: 'part', parts }],
    } }
  }
  return { message: { messageId: 'reply', role: 'ROLE_AGENT', contextId: 'thread', parts, metadata } }
}

async function clientCase(data: JsonObject, field: string) {
  let seen = false
  const link = await createA2AAgentLink({
    baseUrl, streaming: false, allowedOrigins: [baseUrl],
    async fetch(input, init) {
      const incoming = new Request(input, init)
      if (incoming.method === 'GET') return Response.json(card)
      const body = await incoming.json() as { id: number }
      seen = JSON.stringify(body).includes(JSON.stringify(data))
      return Response.json({ jsonrpc: '2.0', id: body.id, result: reply(field, data) })
    },
  })
  if (field === 'raw' || field === 'rawMetadata') {
    const answer = await link.client.sendMessage(request(data, field === 'rawMetadata'))
    return [seen, 'messageId' in answer]
  }
  const result = await link.send({
    teamId: 'team', sender: 'lead', senderAgentId: 'lead', messageId: 'one',
    content: field === 'request'
      ? [{ type: 'native-tool-call', id: 'load', name: 'load', content: [], arguments: data }]
      : [{ type: 'text', text: 'question' }],
  })
  return [seen, result.succeeded, result.text]
}

async function sample() {
  const rows = []
  for (const depth of [2, 124, 125, 126, 127, 128, 200]) {
    const data = tree(depth)
    const row: Record<string, unknown> = { depth }
    for (const field of ['data', 'meta', 'request', 'answer', 'artifact', 'metadata', 'raw', 'rawMetadata']) {
      try {
        row[field] = field === 'data' || field === 'meta'
          ? await serverCase(data, field === 'meta') : await clientCase(data, field)
      } catch (error) { row[field] = String(error).slice(0, 160) }
    }
    rows.push(row)
  }
  return rows
}

const parity = process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'
it('handles nested data parts and metadata at the A2A client and server', async () => {
  const expected = readFileSync(join(dirname(parity), 'a2a_depth.json'), 'utf8')
  expect(await sample()).toEqual(JSON.parse(expected))
})
