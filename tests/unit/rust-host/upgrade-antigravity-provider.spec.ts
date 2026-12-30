import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createUserMessage } from '@alvin0/ai-agent-sdk-core'
import {
  antigravityAdapter, memoryAntigravityCredentialStore,
} from '@alvin0/ai-agent-sdk-provider-antigravity'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'antigravity_provider.json')
const id = 'gemini-account-model'
const login = {
  version: 1 as const, projectId: 'fixture-project', clientId: 'offline', obtainedAt: '2026-11-02T00:00:00.000Z',
  tokens: { access_token: 'fixture-token', refresh_token: 'offline', expires_at: 2_200_000_000_000 },
}
const event = { response: {
  candidates: [{ content: { parts: [{ text: 'Aé🦋' }] }, finishReason: 'STOP' }],
  usageMetadata: { promptTokenCount: 3, candidatesTokenCount: 2, totalTokenCount: 5 },
} }
const data = 'data: ' + JSON.stringify(event) + '\n\n'

async function scenario() {
  const sends: unknown[] = []
  const statuses = [401, 401, 200]
  const provider = 'antigravity'
  const ids = new Set<string>()
  const model = antigravityAdapter({
    authStore: memoryAntigravityCredentialStore(login), models: [{ id, name: 'Example' }],
    async fetch(input, init) {
      const headers = Object.fromEntries(new Headers(init?.headers))
      const body = JSON.parse(String(init?.body))
      expect(body.requestId).toMatch(/^agent-[a-f0-9-]{36}$/)
      expect(body.request.sessionId).toMatch(/^[a-f0-9-]{36}$/)
      ids.add(body.requestId)
      ids.add(body.request.sessionId)
      body.requestId = '<request>'
      body.request.sessionId = '<session>'
      sends.push({ url: String(input), headers, body })
      const status = statuses.shift()
      if (status !== 200) return new Response('{}', { status: status ?? 500 })
      return new Response(data, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const catalog = await model.listModels(provider)
  const resolved = await model.resolveModel(provider, id)
  async function execute() {
    const call = await model.prepareCall(provider, id)
    const events = []
    try {
      for await (const chunk of call.stream({ provider, model: id, system: 'Test',
        messages: [createUserMessage({ source: { kind: 'user' }, content: [{ type: 'text', text: 'hello' }] })],
      })) events.push(chunk)
    } catch (error) {
      const { code, status } = (error as { failure: { code: string, status: number } }).failure
      return { code, status }
    }
    return events
  }
  const failures = await Promise.all([execute(), execute()])
  const success = await execute()
  return { login, catalog, resolved, sends, failures, success, data, unique: ids.size }
}

it('uses the project, session and request identifiers for Cloud Code without replaying a refusal', async () => {
  const row = await scenario()
  expect(row).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
