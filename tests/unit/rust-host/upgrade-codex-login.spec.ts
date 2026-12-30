import { expect, it } from 'vitest'
import {
  getCodexTokens, memoryCodexCredentialStore, refreshCodexTokens, runDeviceCodeLogin,
} from '@alvin0/ai-agent-sdk-provider-codex'

const issuer = 'https://fixture.invalid'
const clientId = 'offline-client'
const tokens = { id_token: 'fixture-id', access_token: 'fixture-access', refresh_token: 'fixture-refresh' }

it('delivers the device prompt before polling, then exchanges the grant and stores it once', async () => {
  const store = memoryCodexCredentialStore()
  const trace: string[] = []
  const fetch: typeof globalThis.fetch = async input => {
    const path = new URL(String(input)).pathname
    trace.push(path)
    if (path.endsWith('/usercode')) {
      return Response.json({ device_auth_id: 'device', user_code: 'ABCDEF', interval: '1' })
    }
    if (path.endsWith('/deviceauth/token')) {
      return Response.json({ authorization_code: 'fixture-code', code_verifier: 'fixture-verifier' })
    }
    return Response.json(tokens)
  }
  await runDeviceCodeLogin(store, { issuer, clientId, fetch }, {
    onPrompt: code => trace.push('prompt-' + code.userCode),
    onPoll: () => trace.push('poll'),
  })
  expect(await getCodexTokens(store, { refreshIfNeeded: false })).toMatchObject(tokens)
  expect(trace).toEqual([
    '/api/accounts/deviceauth/usercode', 'prompt-ABCDEF', 'poll', '/api/accounts/deviceauth/token', '/oauth/token',
  ])
})

it('isolates exceptions from both device progress callbacks', async () => {
  let reads = 0
  const fetch = async () => {
    reads++
    if (reads === 1) return Response.json({ device_auth_id: 'device', user_code: 'code', interval: '1' })
    if (reads === 2) return Response.json({ authorization_code: 'a', code_verifier: 'b' })
    return Response.json(tokens)
  }
  const trace: string[] = []
  await runDeviceCodeLogin(memoryCodexCredentialStore(), { issuer, clientId, fetch }, {
    onPrompt: () => { trace.push('prompt'); throw new Error('application prompt') },
    onPoll: () => { trace.push('poll'); throw new Error('application poll') },
  })
  expect(trace).toEqual(['prompt', 'poll'])
  expect(reads).toBe(3)
})

it('joins one refresh, keeps omitted tokens, and clears the completed flight', async () => {
  const store = memoryCodexCredentialStore({ tokens, loginId: 'fixture-login' })
  let exchanges = 0
  const fetch = async () => Response.json({ access_token: 'refreshed-' + ++exchanges })
  const rotate = () => refreshCodexTokens(store, { issuer, clientId, fetch })
  const results = await Promise.all([rotate(), rotate()])
  expect(exchanges).toBe(1)
  for (const result of results) expect(result).toMatchObject({ ...tokens, access_token: 'refreshed-1' })
  expect(await rotate()).toMatchObject({ ...tokens, access_token: 'refreshed-2' })
  expect(exchanges).toBe(2)
})
