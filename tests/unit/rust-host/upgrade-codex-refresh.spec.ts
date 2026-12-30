import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { getCodexTokens, memoryCodexCredentialStore, refreshCodexTokens } from '@alvin0/ai-agent-sdk-provider-codex'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'codex_refresh.json')
const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const operation = { signal: new AbortController().signal, logger }
const options = { issuer: 'https://offline.invalid', clientId: 'offline' }
const tokens = { id_token: 'fake-id', access_token: 'fake-access', refresh_token: 'fake-refresh' }
const initial = { tokens, loginId: 'fake-login', last_refresh: '2001-01-01T00:00:00.000Z' }

const failures = [
  { status: 401, body: { error: { code: 'invalid_grant' } } },
  { status: 401, body: { error: 'private-provider-detail' } },
  { status: 400, body: { error: 'refresh_token_reused' } },
  { status: 503, body: { code: 'server_error' } },
  { status: 200, body: { access_token: '  ' } },
  { status: 200, body: { id_token: 3 } },
  { status: 200, body: { refresh_token: null } },
]
function reason(error: { code: string, message: string }) {
  return { code: error.code, message: error.message }
}
async function fail() {
  const store = memoryCodexCredentialStore(initial)
  const results = []
  for (const { status, body } of failures) {
    const fetch = async () => Response.json(body, { status })
    results.push(await refreshCodexTokens(store, { ...options, fetch }).catch(reason))
    expect(await getCodexTokens(store, { refreshIfNeeded: false })).toEqual(tokens)
  }
  return results
}

async function winner(loginId: string, status: number) {
  const store = memoryCodexCredentialStore(initial)
  const snapshot = await store.read(operation)
  if (!snapshot) throw new Error('missing initial grant')
  const value = { loginId, tokens: { ...tokens, access_token: 'other-process' } }
  const fetch = async () => {
    await store.commit({ value, expectedRevision: snapshot.revision }, operation)
    return Response.json({ access_token: 'stale' }, { status })
  }
  const result = await refreshCodexTokens(store, { ...options, fetch }).catch(reason)
  expect(await getCodexTokens(store, { refreshIfNeeded: false })).toEqual(value.tokens)
  return { value, status, result }
}

async function legacy() {
  const store = memoryCodexCredentialStore({ tokens })
  await refreshCodexTokens(store, { ...options, fetch: async () => Response.json({ access_token: 'fresh' }) })
  const current = await store.read(operation)
  const file = current?.value
  return { loginId: file?.loginId, mode: file?.auth_mode, tokens: file?.tokens }
}

async function automatic() {
  const store = memoryCodexCredentialStore(initial)
  const sends: string[] = []
  const fetch: typeof globalThis.fetch = async (_, init) => {
    sends.push(String(init?.body))
    return Response.json({ access_token: 'rotated-' + sends.length })
  }
  const get = () => getCodexTokens(store, { ...options, fetch })
  const both = await Promise.all([get(), get()])
  const result = await get()
  const forced = await refreshCodexTokens(store, { ...options, fetch })
  return { sends, both, result, forced }
}

it('compares expiry, concurrent readers, forced refresh, refusals and conflicting writers', async () => {
  const winners = []
  for (const status of [200, 401]) {
    for (const login of ['fake-login', 'different-grant']) winners.push(await winner(login, status))
  }
  const data = {
    initial, legacy: await legacy(), automatic: await automatic(), failures, results: await fail(), winners,
  }
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
