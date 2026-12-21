import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { memoryCopilotCredentialStore, runCopilotDeviceLogin } from '../../packages/provider-copilot/src/index.ts'

const fixture = new URL('../fixtures/parity/copilot/oauth.json', import.meta.url)
const replies = [
  { device_code: 'offline-device-fixture', user_code: 'ABCD-1234', verification_uri: 'https://example.invalid/sign-in',
    expires_in: 120, interval: '2s' },
  { error: 'authorization_pending', interval: '3' },
  { error: 'slow_down', interval: 4 },
  { access_token: 'offline-access-fixture', token_type: 'bearer', scope: 'read:user', login: 'fixture-user', id: 123 },
]

it('replays the TypeScript Copilot device login recording', async () => {
  const initialTime = 1_800_000_000_000
  let time = initialTime
  const polls: number[][] = []
  const waits: number[] = []
  const requests: unknown[] = []
  const prompts: unknown[] = []
  const store = memoryCopilotCredentialStore()
  const result = await runCopilotDeviceLogin(store, {
    clientId: 'fixture-client',
    fetch: async (url, init) => {
      const reply = replies[requests.length]
      if (reply === undefined) throw new Error('Unexpected OAuth request')
      requests.push({ path: new URL(String(url)).pathname, method: init?.method, body: init?.body,
        headers: Object.fromEntries(new Headers(init?.headers)), redirect: init?.redirect })
      return Response.json(reply)
    },
    timer: {
      now: () => time,
      setTimeout(callback, ms) {
        waits.push(ms)
        time += ms
        callback()
        return 0
      },
      clearTimeout() {},
    },
  }, {
    onPrompt: code => { prompts.push(code) },
    onPoll: (elapsed, interval) => { polls.push([elapsed, interval]) },
  })
  const operation = {
    signal: new AbortController().signal,
    logger: {
      child() { return this },
      trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {},
    },
  }
  const stored = (await store.read(operation))?.value
  const recorded = { initialTime, replies, polls, waits, requests, prompts, result, stored }
  expect(JSON.parse(JSON.stringify(recorded))).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
