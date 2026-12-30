import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { createAgentCardFromDefinition, Role } from '@alvin0/ai-agent-sdk-a2a/server'
import {
  createA2AAgentLink, linkA2AAgent,
  type A2ALinkableTeam, type Client, type ClientFactory, type RequestOptions, type SendMessageRequest,
} from '@alvin0/ai-agent-sdk-a2a/client'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'a2a_options.json')
const definition = defineAgent({ id: 'peer', provider: 'test', model: 'mock', instructions: 'Offline.' })
const card = createAgentCardFromDefinition(definition, { url: 'https://peer.example/rpc' })

function recording() {
  const evidence: unknown[] = []
  const capture = (_: string, fields?: Readonly<Record<string, unknown>>) => {
    if (fields?.integrationFamily === 'a2a-client-link') {
      evidence.push([fields.integrationOperation, fields.kind, fields.status ?? null, fields.errorCode ?? null])
    }
  }
  const logger = {
    child() { return this }, trace: capture, debug: capture, info: capture,
    warn: capture, error: capture, fatal: capture,
  }
  return { logger, evidence }
}

async function send(factory: boolean) {
  const { logger, evidence } = recording()
  const calls: unknown[] = []
  const client = {
    async sendMessage(request: SendMessageRequest, options: RequestOptions) {
      const message = request.message
      calls.push([message?.messageId, message?.contextId, message?.metadata, options.serviceParameters,
        options.signal?.aborted])
      return {
        messageId: 'reply', contextId: 'ctx', taskId: '', role: Role.ROLE_AGENT,
        parts: [{ content: { $case: 'text', value: 'OK' }, mediaType: 'text/plain', filename: '' }],
        referenceTaskIds: [], extensions: [],
      }
    },
  } as unknown as Client
  const clientFactory = {
    async createFromAgentCard(peer: typeof card) { calls.push(['factory', peer.name]); return client },
  } as unknown as ClientFactory
  const options = factory ? { agentCard: card, clientFactory } : { agentId: 'peer', client }
  const serviceParameters = { 'x-tenant': 'demo' }
  const link = await createA2AAgentLink({ ...options, serviceParameters, logger, streaming: false })
  serviceParameters['x-tenant'] = 'not used'
  const results = []
  for (const messageId of ['one', 'two']) {
    results.push(await link.send({ teamId: 't', sender: 'lead', senderAgentId: 'chief', logger,
      messageId, content: [{ type: 'text', text: 'ask' }] }))
  }
  return { evidence, calls, results, id: link.agentId, card: link.agentCard?.name ?? null }
}

async function registration(fail: boolean) {
  const { logger, evidence } = recording()
  let removals = 0
  const team: A2ALinkableTeam = {
    linkAgent() {
      return () => {
        removals++
        if (fail) throw new Error('internal removal failure')
      }
    },
  }
  const linked = await linkA2AAgent(team, { name: 'helper', agentId: 'remote', logger, client: {} as Client })
  const reports = [linked.unlinkWithReport(), linked.unlinkWithReport()]
  linked.unlink()
  return { evidence, reports, removals }
}

it('resolves injected A2A clients and reports the original outcome on repeated unlink', async () => {
  const observed = { direct: await send(false), factory: await send(true),
    ok: await registration(false), failed: await registration(true) }
  expect(observed).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
