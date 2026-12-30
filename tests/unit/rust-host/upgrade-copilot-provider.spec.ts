import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createUserMessage } from '@alvin0/ai-agent-sdk-core'
import { copilotAdapter, memoryCopilotCredentialStore } from '@alvin0/ai-agent-sdk-provider-copilot'
import { frames } from './upgrade-stream-pipeline-fixture'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'copilot_provider.json')
const login = { version: 1 as const, github: { token: 'offline', scope: 'read:user' }, clientId: 'offline' }
const token = { token: 'offline-api', expires_at: 2_200_000_000 }
const data = { responses: frames('responses').join(''), chat: frames('chat').join('') }

async function scenario(id: string, override = false) {
  const sends: unknown[] = []
  const ids: string[] = []
  const decisions: unknown[] = []
  const statuses = [401, 401, 200]
  let exchanges = 0
  const provider = 'copilot'
  const model = copilotAdapter({
    authStore: memoryCopilotCredentialStore(login),
    ...override && { endpointOverrides: { [id]: 'responses' as const } },
    models: [{ id, name: 'Example' }],
    onEndpointDecision: route => { decisions.push(route) },
    async fetch(input, init) {
      const url = String(input)
      if (url.endsWith('/token')) {
        exchanges++
        return Response.json(token)
      }
      const headers = Object.fromEntries(new Headers(init?.headers))
      const body = JSON.parse(String(init?.body))
      for (const [object, key] of [[headers, 'x-request-id'], [body, 'prompt_cache_key']] as const) {
        expect(object[key]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
        if (!ids.includes(object[key])) ids.push(object[key])
        object[key] = 'uuid-' + ids.indexOf(object[key])
      }
      sends.push({ url, headers, body })
      const status = statuses.shift()
      if (status !== 200) return new Response('{}', { status: status ?? 500 })
      const stream = url.endsWith('/responses') ? data.responses : data.chat
      return new Response(stream, { headers: { 'content-type': 'text/event-stream' } })
    },
  })
  const catalog = await model.listModels(provider)
  const resolved = await model.resolveModel(provider, id)
  async function execute() {
    const call = await model.prepareCall(provider, id)
    const events = []
    try {
      for await (const event of call.stream({ provider, model: id, system: 'Test',
        messages: [createUserMessage({ source: { kind: 'user' }, content: [{ type: 'text', text: 'hello' }] })],
      })) events.push(event)
    } catch (error) {
      const { code, status } = (error as { failure: { code: string, status: number } }).failure
      return { code, status }
    }
    return events
  }
  const failures = await Promise.all([execute(), execute()])
  const success = await execute()
  return { id, override, catalog, resolved, decisions, sends, failures, success, exchanges }
}

it('uses the Copilot route for each send and shares the exchanged token after refusals', async () => {
  const calls = [await scenario('gpt-6-luna'), await scenario('codex-offline'), await scenario('gpt-6-luna', true)]
  expect({ login, token, data, calls }).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
