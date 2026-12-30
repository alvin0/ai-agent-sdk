import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  exchangeCopilotToken, createCopilotTokenCache, memoryCopilotCredentialStore, getCopilotToken,
} from '@alvin0/ai-agent-sdk-provider-copilot'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'copilot_tokens.json')
const github = { token: 'fixture-grant' }
const fresh = { token: 'offline-api', expires_at: 4102444800, refresh_in: 3600,
  endpoints: { api: 'https://untrusted.invalid' } }

async function run(status: number, body: object, url?: string) {
  const sends: unknown[] = []
  const result = await exchangeCopilotToken(github, {
    ...url && { githubApiBaseUrl: url },
    async fetch(input, init) {
      sends.push({ url: String(input), method: init?.method, headers: Object.fromEntries(new Headers(init?.headers)) })
      return Response.json(body, { status })
    },
  }).catch((error: { code: string, kind: string, message: string }) =>
    ({ code: error.code, kind: error.kind, message: error.message }))
  return { sends, result, status, body, url }
}

async function shared() {
  const store = memoryCopilotCredentialStore({ version: 1, github })
  const calls: string[] = []
  const tokenCache = createCopilotTokenCache({
    async fetch(_, init) {
      calls.push(String(new Headers(init?.headers).get('authorization')))
      return Response.json({ ...fresh, token: 'api-' + calls.length })
    },
  })
  const get = (forceRefresh = false) => getCopilotToken(store, { tokenCache, forceRefresh })
  const both = await Promise.all([get(), get()])
  const cached = await get()
  const forced = await get(true)
  return { calls, both, cached, forced }
}

it('compares Copilot grant exchange, pinning, API token caching, redaction and rejection', async () => {
  const cases = [
    await run(200, fresh),
    await run(401, { message: 'refused fixture-grant' }),
    await run(403, { message: 'forbidden fixture-grant' }),
    await run(503, { message: 'unavailable' }),
    await run(200, { token: 'no-expiry' }),
    await run(200, fresh, 'https://api.tenant.ghe.com'),
    await run(200, fresh, 'http://internal.invalid'),
  ]
  const data = { github, cases, shared: await shared() }
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
