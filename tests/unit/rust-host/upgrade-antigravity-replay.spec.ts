import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { antigravityPlugin, memoryAntigravityCredentialStore } from '@alvin0/ai-agent-sdk-provider-antigravity'
import { tool } from './upgrade-fixture'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'antigravity_replay.json')
const id = 'gemini-account-model'
const login = {
  version: 1 as const, projectId: 'fixture-project', clientId: 'offline', obtainedAt: '2026-11-02T00:00:00.000Z',
  tokens: { access_token: 'fixture-token', refresh_token: 'fixture-refresh', expires_at: 2_200_000_000_000 },
}
function sse(parts: object[]) {
  const candidates = [{ content: { parts }, finishReason: 'STOP' }]
  return 'data: ' + JSON.stringify({ response: { candidates } }) + '\n\n'
}
const first = sse([
  { text: 'Checking.', thought: true, thoughtSignature: 'signed-🦋' },
  { functionCall: { name: 't', id: 'ask', args: {} }, thoughtSignature: 'call-signature' },
])
const done = sse([{ text: 'OK' }])

async function scenario() {
  const inputs: unknown[] = []
  const requests = new Set<string>()
  const sessions: string[] = []
  const model = antigravityPlugin({
    authStore: memoryAntigravityCredentialStore(login), models: [{ id }],
    async fetch(_, init) {
      const body = JSON.parse(String(init?.body))
      requests.add(body.requestId)
      sessions.push(body.request.sessionId)
      inputs.push(body.request.contents)
      return new Response(inputs.length === 1 ? first : done, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const runtime = await createAgentRuntime({ providers: [model] })
  const calls: string[] = []
  const agent = runtime.agent({ id: 'a', instructions: 'Check', model: { provider: 'antigravity', id },
    tools: [tool(callId => { calls.push(callId); return 1 })] })
  const session = agent.createSession()
  try {
    const events = []
    const stream = session.stream('lookup')
    for await (const event of stream) {
      if (event.type === 'reasoning-delta' || event.type === 'assistant-reasoning') {
        events.push([event.type, event.text, event.reasoningKind])
      }
    }
    const reply = await stream.result
    const saved = session.snapshot()
    const restored = agent.resumeSession(JSON.parse(JSON.stringify(saved)) as typeof saved)
    try {
      const next = await restored.run('again')
      expect(sessions).toEqual(Array(3).fill(session.conversationId))
      expect(requests.size).toBe(3)
      return { login, first, done, inputs, events, calls, text: [reply.text, next.text] }
    } finally { await restored.close() }
  } finally {
    await session.close()
    await runtime.close()
  }
}

it('retains session correlation and signed Cloud Code replay through tool execution and resume', async () => {
  const report = await scenario()
  expect(report).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
