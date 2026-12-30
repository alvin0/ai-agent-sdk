import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createAgentRuntime, ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import type { ResolvedModelInfo, StreamChunk } from '@alvin0/ai-agent-sdk-core'
import { defineModelProviderPlugin } from '@alvin0/ai-agent-sdk-core/provider'
import { createManagedAgentTeam, defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createA2AAgentLink } from '@alvin0/ai-agent-sdk-a2a/client'
import {
  A2A_PROTOCOL_VERSION, ServerCallContext, createAgentCardFromDefinition, createDefinedAgentA2AServer,
  JsonRpcTransportHandler,
} from '@alvin0/ai-agent-sdk-a2a/server'
import { gate } from './team-script-fixture'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_team.json')
const definition = defineAgent({ id: 'peer', provider: 'offline', model: 'test', instructions: 'Test only' })
const agentCard = createAgentCardFromDefinition(definition, { url: 'https://peer.example/rpc' })

class Peer extends ModelAdapter {
  async * stream(): AsyncIterable<StreamChunk> {
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'echo work' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
  override async resolveModel(provider: string, id: string): Promise<ResolvedModelInfo> {
    return { provider, id, name: id, reasoning: { efforts: [{ id: ReasoningEffortId('medium'), name: 'medium' }] } }
  }
}

async function local(events: unknown[]) {
  const plugin = defineModelProviderPlugin({
    id: 'test', family: 'test', displayName: 'Peer', routes: ['offline'],
    setup(registry) { registry.registerAdapter(new Peer()) },
  })
  return createAgentRuntime({ providers: [plugin], observability: {
    mode: 'operational', minimumLogLevel: 'trace', exporters: [{
      boundary: 'none', ownership: 'owned', requirement: 'best-effort',
      exporter: { kind: 'observation-exporter', apiVersion: 1, id: 'sink', supportedBoundaries: ['none'],
        async ready() {}, async shutdown() {},
        async export(batch) {
          events.push(...batch.events)
          return { batchId: batch.id, acceptedEventIds: batch.events.map(e => e.eventId),
            acceptedRunIds: batch.runRecords.map(r => r.runId) }
        },
      },
    }],
  } })
}

function evidence(events: unknown[]) {
  const rows: unknown[] = []
  for (const event of events) {
    const raw = event as { data?: { fields?: Record<string, unknown> }; fields?: Record<string, unknown> }
    const fields = raw.data?.fields ?? raw.fields
    if (fields?.integrationFamily === 'a2a-client-link') {
      rows.push([fields.teamId, fields.member, fields.integrationOperation, fields.kind, fields.status ?? null])
    }
  }
  return rows
}

async function roundTrip(maxOutputBytes: number) {
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], new Peer())
  const server = createDefinedAgentA2AServer({ agent: definition, agentCard, registry, maxOutputBytes })
  const handler = new JsonRpcTransportHandler(server.requestHandler)
  const ctx = new ServerCallContext({
    requestedVersion: A2A_PROTOCOL_VERSION, tenant: 'org', user: { isAuthenticated: true, userName: 'lead' },
  })
  const events: unknown[] = []
  const runtime = await local(events)
  const lead = runtime.agent({ id: 'lead', model: { provider: 'offline', id: 'test' }, instructions: 'Lead' })
  const team = runtime.team({ id: 'linked', members: [{ name: 'lead', agent: lead }] })
  const calls: unknown[] = []
  try {
    const transport = await createA2AAgentLink({ agentCard, streaming: false,
      async fetch(input, init) {
        const request = new Request(input, init)
        const body = await request.json() as { params: { message: unknown } }
        calls.push(body.params.message)
        return Response.json(await handler.handle(body, ctx))
      },
    })
    team.linkAgent({ name: 'remote', transport })
    const row = await team.sendMessage({ from: 'lead', target: 'remote', message: 'work', delivery: 'wakeup' })
    await team.close()
    await runtime.close()
    const result = row.result
    if (!result?.taskId || !result.contextId || !row.messageId) throw new Error('Missing remote identity')
    return { calls: JSON.parse(JSON.stringify(calls).replaceAll(row.messageId, 'ID')),
      status: row.status, target: row.target, result: { ...result, taskId: 'TASK', contextId: 'CONTEXT' },
      evidence: evidence(events) }
  } finally {
    await server.executor.disposeWithReport()
    await runtime.close()
  }
}

async function interrupt() {
  const registry = new ModelRegistry()
  registry.registerAdapter(['offline'], new Peer())
  const lead = defineAgent({ id: 'lead', provider: 'offline', model: 'test', instructions: 'Lead' })
  const team = createManagedAgentTeam({
    registry, lead, workerTemplate: definition, delegationMode: 'proactive',
    progressiveToolDisclosure: false, team: { id: 'linked', operationTimeoutMs: 200 },
  })
  const controller = new AbortController()
  const entered = gate()
  const calls: string[] = []
  const transport = await createA2AAgentLink({ agentCard, streaming: false,
    async fetch(input, init) {
      const request = new Request(input, init)
      const { params } = await request.json() as { params: { message: { parts: { text: string }[] } } }
      const part = params.message.parts.at(-1)
      if (!part) throw new Error('Missing message')
      calls.push(part.text)
      entered.open()
      return new Promise<Response>((_, reject) => {
        request.signal.addEventListener('abort', () => reject(request.signal.reason), { once: true })
      })
    },
  })
  team.team.linkAgent({ name: 'remote', transport })
  const send = async (message: string, signal?: AbortSignal) => {
    try {
      await team.team.sendMessage({ from: 'lead', target: 'remote', message, delivery: 'wakeup',
        ...(signal ? { signal } : {}) })
      return 'unexpected'
    } catch (error) { return error instanceof Error ? error.message : String(error) }
  }
  try {
    const first = send('first', controller.signal)
    await entered.passed()
    const queued = send('queued')
    controller.abort(new Error('stop'))
    return { first: await first, queued: await queued, calls, retained: team.team.messages().length }
  } finally { await team.dispose() }
}

it('links a remote A2A agent, reports failed tasks and cancels transport work', async () => {
  const cases = { ok: await roundTrip(2048), failed: await roundTrip(1), interrupted: await interrupt() }
  expect(cases).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
