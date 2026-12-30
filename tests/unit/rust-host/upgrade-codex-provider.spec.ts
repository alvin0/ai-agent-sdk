import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { createUserMessage } from '@alvin0/ai-agent-sdk-core'
import { codexAdapter, memoryCodexCredentialStore } from '@alvin0/ai-agent-sdk-provider-codex'
import { frames } from './upgrade-stream-pipeline-fixture'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'codex_provider.json')
const id = 'gpt-6-luna'
const data = frames('responses').join('')

async function scenario(scoped: boolean) {
  const account = { chatgpt_account_id: 'fixture-id', chatgpt_account_is_fedramp: true }
  const claims = { 'https://api.openai.com/auth': account }
  const jwt = 'header.' + Buffer.from(JSON.stringify(claims)).toString('base64url') + '.fixture'
  const tokens = { id_token: scoped ? jwt : 'fake', access_token: 'fixture-token', refresh_token: 'offline-refresh' }
  const authStore = memoryCodexCredentialStore({ tokens, loginId: 'offline-login' })
  const sends: unknown[] = []
  const statuses = [401, 401, 200]
  const provider = 'codex'
  let rotations = 0
  const model = codexAdapter({
    authStore, promptCacheKey: 'fixture-key',
    ...scoped && { originator: 'custom' },
    models: [{ id, name: 'Example' }],
    oauth: { async fetch() { rotations++; throw new Error('unexpected refresh') } },
    async fetch(input, init) {
      const headers = Object.fromEntries(new Headers(init?.headers))
      sends.push({ url: String(input), headers, body: JSON.parse(String(init?.body)) })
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
  return { scoped, tokens, catalog, resolved, sends, failures, success, rotations }
}

it('uses Codex account headers and does not refresh a fresh login on two concurrent refusals', async () => {
  const rows = { data, calls: [await scenario(false), await scenario(true)] }
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
