import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import {
  memoryCodexCredentialStore, refreshCodexTokens, requestDeviceCode,
} from '@alvin0/ai-agent-sdk-provider-codex'

const fixture = new URL('../fixtures/parity/provider-codex/auth-glue.json', import.meta.url)
const issuer = 'https://auth.example.invalid'
const local = 'offline-credential-fixture'

it('replays Codex device authorization and concurrent credential rotation', async () => {
  const requests: unknown[] = []
  const deviceReply = { device_auth_id: 'fixture-device', user_code: 'ABCD-1234', interval: '2s' }
  const refreshReply = { access_token: local + '-updated' }
  const options = {
    issuer: issuer + '/', clientId: 'fixture-client',
    fetch: (async (url, init) => {
      const path = new URL(String(url)).pathname
      requests.push({
        path, method: init?.method, redirect: init?.redirect,
        contentType: new Headers(init?.headers).get('content-type'),
        body: String(init?.body).replaceAll(local, '<credential>'),
      })
      return Response.json(path.endsWith('/usercode') ? deviceReply : refreshReply)
    }) satisfies typeof fetch,
  }
  const device = await requestDeviceCode(options)
  const store = memoryCodexCredentialStore({
    auth_mode: 'chatgpt', loginId: 'fixture-login', last_refresh: '2000-01-01T00:00:00.000Z',
    tokens: { id_token: local, access_token: local, refresh_token: local },
  })
  const result = await Promise.all([refreshCodexTokens(store, options), refreshCodexTokens(store, options)])
  const verify = result.map(value => ({
    updated: value.access_token === refreshReply.access_token,
    retainedRefresh: value.refresh_token === local,
    retainedId: value.id_token === local,
    account: value.account_id,
  }))
  const data = { requests, deviceReply, device, verify }
  expect(data).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
