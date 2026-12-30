import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createAgentCardFromDefinition } from '@alvin0/ai-agent-sdk-a2a/server'
import { createA2AAgentLink, linkA2AAgent, type A2ALinkableTeam } from '@alvin0/ai-agent-sdk-a2a/client'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_link.json')
const baseUrl = 'https://peer.example'
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const card = createAgentCardFromDefinition(definition, { url: baseUrl + '/rpc' })
const contextId = 'thread'
const taskId = 'work'
const frames = [
  { task: { id: taskId, contextId, status: { state: 'TASK_STATE_SUBMITTED' } } },
  { statusUpdate: { taskId, contextId, status: { state: 'TASK_STATE_WORKING' } } },
  { artifactUpdate: {
    taskId, contextId, artifact: { artifactId: 'a', parts: [{ text: 'Hi ', mediaType: 'text/plain' }] },
  } },
  { artifactUpdate: {
    taskId, contextId, artifact: { artifactId: 'a', parts: [{ text: 'Châu', mediaType: 'text/plain' }] },
    append: true, lastChunk: true,
  } },
  { statusUpdate: { taskId, contextId, status: { state: 'TASK_STATE_COMPLETED' } } },
]

function response(id: number) {
  const sse = frames.map(result => 'data: ' + JSON.stringify({ jsonrpc: '2.0', id, result }) + '\n\n').join('')
  const bytes = new TextEncoder().encode(sse)
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (let i = 0; i < bytes.length; i += 13) controller.enqueue(bytes.slice(i, i + 13))
      controller.close()
    },
  })
  return new Response(body, { headers: { 'content-type': 'text/event-stream' } })
}

async function run(mode: string) {
  const roster: unknown[] = []
  const team: A2ALinkableTeam = {
    linkAgent({ name, description, transport }) {
      roster.push([name, description, transport.agentId, transport.protocol])
      return () => {
        roster.push('removed')
        if (mode === 'events') throw new Error('private error')
      }
    },
  }
  const calls: unknown[] = []
  const events: unknown[] = []
  const opts = await linkA2AAgent(team, {
    name: 'helper', description: 'Responds', agentId: 'remote', agentCard: card, requireHttps: true,
    acceptedOutputModes: ['text/plain'], historyLength: 1,
    serviceParameters: { authorization: 'Bearer invented', 'x-team': 'demo' },
    maxStreamBytes: mode === 'bytes' ? 1 : 10000, maxStreamEvents: mode === 'events' ? 2 : 6,
    onStreamEvent(event) { events.push(event) },
    async fetch(input, init) {
      const request = new Request(input, init)
      const headers = Object.fromEntries(request.headers.entries())
      const body = await request.json() as { id: number }
      calls.push({ url: request.url, method: request.method, headers, body: { ...body, id: typeof body.id } })
      return response(body.id)
    },
  })
  const results: unknown[] = []
  try {
    for (const messageId of ['m1', 'm2']) {
      const result = await opts.link.send({
        teamId: 'team', sender: 'lead', senderAgentId: 'lead', messageId,
        content: [{ type: 'text', text: messageId }, { type: 'image', source: { kind: 'url', url: baseUrl + '/x' } }],
      })
      results.push(result)
    }
  } catch (error) {
    results.push(error instanceof Error ? error.message : String(error))
  }
  const reports = [opts.unlinkWithReport(), opts.unlinkWithReport()]
  opts.unlink()
  return { roster, reports, calls, events, results }
}

function singleMessage() {
  const content = [{ type: 'text' as const, text: 'x' }]
  return { teamId: 't', sender: 'a', senderAgentId: 'a', messageId: 'm', content }
}

async function redirect(allowRedirects: boolean) {
  const headers: unknown[] = []
  const requests: string[] = []
  const link = await createA2AAgentLink({
    agentCard: card, allowRedirects, serviceParameters: { authorization: 'Bearer invented', 'x-team': 'demo' },
    async fetch(input, init) {
      const request = new Request(input, init)
      requests.push(request.url)
      headers.push([request.headers.get('authorization'), request.headers.get('x-team')])
      if (requests.length === 1) {
        return new Response(null, { status: 307, headers: { location: 'https://other.example/agent' } })
      }
      const body = await request.json() as { id: number }
      return response(body.id)
    },
  })
  try {
    const result = await link.send(singleMessage())
    return { headers, requests, result }
  } catch (error) {
    return { headers, requests, error: error instanceof Error ? error.message : String(error) }
  }
}

async function dialect(binding: string, version: string, streaming: boolean) {
  const calls: unknown[] = []
  const legacyCompat = version === '0.3'
  const agentCard = {
    ...card,
    supportedInterfaces: card.supportedInterfaces.map(i => ({
      ...i, url: 'https://peer.example/agent', protocolBinding: binding, protocolVersion: version,
    })),
  }
  try {
    const link = await createA2AAgentLink({
      agentCard, streaming, legacyCompat,
      async fetch(input, init) {
        const request = new Request(input, init)
        const headers = Object.fromEntries(request.headers.entries())
        const body = await request.json() as Record<string, unknown>
        const id = typeof body.id === 'number' ? body.id : undefined
        calls.push({ url: request.url, method: request.method, headers,
          body: { ...body, id: id === undefined ? id : 1 } })
        const message = { messageId: 'reply', contextId, role: 'ROLE_AGENT', parts: [{ text: 'response' }] }
        if (streaming) {
          const data = JSON.stringify({ message })
          return new Response('data: ' + data + '\n\n', { headers: { 'content-type': 'text/event-stream' } })
        }
        if (!legacyCompat) return Response.json({ message })
        const result = { ...message, kind: 'message', role: 'agent', parts: [{ kind: 'text', text: 'response' }] }
        return Response.json({ jsonrpc: '2.0', id, result })
      },
    })
    const result = await link.send(singleMessage())
    return { calls, result }
  } catch (error) {
    return { calls, error: error instanceof Error ? error.message : String(error) }
  }
}

async function httpLimit(declared: boolean) {
  const events: unknown[] = []
  const link = await createA2AAgentLink({
    agentCard: card, maxTransportBytes: 10,
    onStreamEvent(event) { events.push(event) },
    async fetch() {
      const headers = new Headers({ 'content-type': 'text/event-stream' })
      if (declared) headers.set('content-length', '12')
      return new Response(declared ? 'data:' : 'data: ' + 'x'.repeat(6), { headers })
    },
  })
  try {
    await link.send(singleMessage())
    return { events }
  } catch (error) {
    return { events, error: error instanceof Error ? error.message : String(error) }
  }
}

async function deadline() {
  const link = await createA2AAgentLink({
    agentCard: card, timeoutMs: 15,
    fetch(input, init) {
      const { signal } = new Request(input, init)
      return new Promise<Response>((_, reject) => {
        signal.throwIfAborted()
        signal.addEventListener('abort', () => reject(signal.reason), { once: true })
      })
    },
  })
  try {
    await link.send(singleMessage())
    throw new Error('Missing deadline')
  } catch (error) {
    return error instanceof Error ? error.message : String(error)
  }
}

it('links an authenticated streaming peer, limits updates, resumes its context and unlinks once', async () => {
  const report = {
    deadline: await deadline(), declared: await httpLimit(true), received: await httpLimit(false),
    rest: await dialect('HTTP+JSON', '1.0', false), restStream: await dialect('HTTP+JSON', '1.0', true),
    old: await dialect('JSONRPC', '0.3', false),
    followed: await redirect(true), blocked: await redirect(false),
    card, frames, ok: await run('ok'), events: await run('events'), bytes: await run('bytes'),
  }
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
