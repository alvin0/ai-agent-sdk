import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import {
  completeBrowserLogin, createBrowserAuthorization, getCodexTokens, memoryCodexCredentialStore,
  refreshCodexTokens, runDeviceCodeLogin,
} from '@alvin0/ai-agent-sdk-provider-codex'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'codex_flows.json')
const issuer = 'https://offline.invalid'
const clientId = 'offline'
const tokens = { id_token: 'offline-id', access_token: 'offline-access', refresh_token: 'offline-refresh' }
const deviceCode = { device_auth_id: 'offline-device', user_code: 'AABBCC', interval: '1' }
const deviceGrant = { authorization_code: 'offline-code', code_verifier: 'offline-verifier' }

function capture(trace: unknown[], verifier?: string) {
  return async (input: unknown, init?: RequestInit) => {
    const path = new URL(String(input)).pathname
    const headers = Object.fromEntries(new Headers(init?.headers))
    let body = String(init?.body)
    if (verifier) {
      expect(new URLSearchParams(body).get('code_verifier')).toBe(verifier)
      body = body.replace(verifier, '{verifier}')
    }
    trace.push({ path, method: init?.method, headers, body })
    if (path.endsWith('/usercode')) return Response.json(deviceCode)
    if (path.endsWith('/deviceauth/token')) return Response.json(deviceGrant)
    if (body.includes('offline-refresh')) return Response.json({ access_token: 'offline-rotated' })
    return Response.json(tokens)
  }
}

async function device() {
  const trace: unknown[] = []
  const store = memoryCodexCredentialStore()
  const options = { issuer, clientId, fetch: capture(trace) }
  await runDeviceCodeLogin(store, options, {
    onPrompt(code) { trace.push({ prompt: code }) },
    onPoll() { trace.push('poll') },
  })
  trace.push(await getCodexTokens(store, { refreshIfNeeded: false }))
  const refresh = () => refreshCodexTokens(store, options)
  const [first, second] = await Promise.all([refresh(), refresh()])
  expect(first).toEqual(second)
  trace.push(first)
  return trace
}

async function browser() {
  const trace: unknown[] = []
  const store = memoryCodexCredentialStore()
  const auth = await createBrowserAuthorization({ issuer, clientId, workspaceId: 'fixture-workspace' })
  const query = new URL(auth.url)
  expect(query.searchParams.get('state')).toBe(auth.state)
  expect(query.searchParams.get('code_challenge')).toHaveLength(43)
  query.searchParams.set('state', '{state}')
  query.searchParams.set('code_challenge', '{challenge}')
  trace.push({ url: query.href, state: auth.state.length, verifier: auth.codeVerifier.length })
  const options = { issuer, clientId, fetch: capture(trace, auth.codeVerifier) }
  const complete = (state: string) => completeBrowserLogin(store, auth,
    new URLSearchParams({ code: 'fixture', state }), options)
  const failure = await complete('invalid').then(() => null, (error: { code: string, message: string }) =>
    ({ code: error.code, message: error.message }))
  expect(failure?.code).toBe('CODEX_AUTH_STATE_MISMATCH')
  trace.push(failure)
  await complete(auth.state)
  trace.push(await getCodexTokens(store, { refreshIfNeeded: false }))
  return trace
}

it('records browser and device login, state refusal, grant exchange and rotation', async () => {
  const flows = { device: await device(), browser: await browser(), deviceCode, deviceGrant, tokens }
  expect(flows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
