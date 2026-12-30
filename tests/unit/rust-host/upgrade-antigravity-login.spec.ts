import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  completeAntigravityLogin, createAntigravityAuthorization, createAntigravityCredentialResolver,
  memoryAntigravityCredentialStore,
} from '@alvin0/ai-agent-sdk-provider-antigravity'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'

const directory = dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json')
const fixture = join(directory, 'antigravity_login.json')
const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const operation = { signal: new AbortController().signal, logger }
const root = 'https://fixture.invalid'
const clientId = 'offline'
const redirectUri = 'http://localhost:51121/oauth-callback'
const options = {
  clientId, clientSecret: 'fixture', authorizationUrl: root + '/consent',
  tokenUrl: root + '/token', userInfoUrl: root + '/account', baseUrl: root,
}
const replies = [
  { access_token: 'first', refresh_token: 'offline-refresh', expires_in: 3600 },
  { cloudaicompanionProject: { id: 'offline-project' } },
  { email: 'user@example.test' },
  { access_token: 'renewed', expires_in: 3600 },
]

function reason(error: { code: string, message: string }) {
  return { code: error.code, message: error.message }
}

async function login() {
  const auth = await createAntigravityAuthorization({ ...options, redirectUri })
  const url = new URL(auth.url)
  for (const key of ['state', 'code_challenge']) {
    expect(url.searchParams.get(key)).toHaveLength(43)
    url.searchParams.set(key, '<random>')
  }
  const sends: unknown[] = []
  const fetch: typeof globalThis.fetch = async (input, init) => {
    const path = new URL(String(input)).pathname
    const body = String(init?.body ?? '').replace(auth.verifier, '<verifier>')
    const headers = Object.fromEntries(new Headers(init?.headers))
    sends.push({ path, method: init?.method ?? 'GET', headers, body })
    return Response.json(replies[sends.length - 1])
  }
  const store = memoryAntigravityCredentialStore()
  const callback = (state: string) => completeAntigravityLogin(store, auth,
    new URLSearchParams({ code: 'fixture-code', state }), { ...options, fetch })
  const mismatch = await callback('incorrect').catch(reason)
  const result = await callback(auth.state)
  const replay = await callback(auth.state).catch(reason)
  const file = (await store.read(operation))?.value
  if (!file) throw new Error('expected a stored login')
  const expired = { ...file, tokens: { ...file.tokens, expires_at: 0 } }
  const old = memoryAntigravityCredentialStore(expired)
  const resolve = () => createAntigravityCredentialResolver(old, { ...options, fetch })(operation)
  const both = await Promise.all([resolve(), resolve()])
  const refreshed = both.map(({ tokens }) => [tokens.access_token, tokens.refresh_token])
  const { loginId, obtainedAt, tokens, ...fields } = file
  expect(loginId).toHaveLength(36)
  expect(Date.parse(obtainedAt)).toBeGreaterThan(0)
  expect(tokens.expires_at).toBeGreaterThan(Date.now())
  const credentials = [tokens.access_token, tokens.refresh_token]
  return { url: url.toString(), mismatch, result, replay, sends, fields, credentials, refreshed, replies }
}

it('compares browser state, PKCE, discovery, credential persistence and concurrent renewal', async () => {
  const data = await login()
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
