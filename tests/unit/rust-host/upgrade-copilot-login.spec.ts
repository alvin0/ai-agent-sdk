import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { expect, it } from 'vitest'
import { memoryCopilotCredentialStore, runCopilotDeviceLogin } from '@alvin0/ai-agent-sdk-provider-copilot'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'

const fixture = join(dirname(process.env.RUST_AGENT_FIXTURE ?? 'rust/consumer/tests/parity.json'), 'copilot_login.json')
const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const operation = { signal: new AbortController().signal, logger }
const code = {
  device_code: 'offline-id', user_code: 'offline-user',
  verification_uri: 'https://github.com/login/device', expires_in: 90, interval: 2,
}
const pending = { error: 'authorization_pending' }
const approved = { access_token: 'offline-token', token_type: 'bearer', scope: 'read:user' }

async function scenario(replies: object[]) {
  const store = memoryCopilotCredentialStore()
  let now = 0
  let cursor = 0
  const trace: unknown[] = []
  const result = await runCopilotDeviceLogin(store, {
    clientId: 'fixture-client',
    async fetch(input, init) {
      const headers = Object.fromEntries(new Headers(init?.headers))
      trace.push({ url: String(input), method: init?.method, headers, body: init?.body })
      return Response.json(replies[cursor++] ?? { error: 'expired_token' })
    },
    timer: {
      now: () => now,
      setTimeout(handler, ms) {
        queueMicrotask(() => { now += ms; handler() })
        return {}
      },
      clearTimeout() {},
    },
  }, {
    onPrompt(prompt) { trace.push({ prompt }) },
    onPoll(elapsed, interval) { trace.push({ elapsed, interval }) },
  }).then(
    ({ scope, login, accountId }) => ({ scope, login, accountId }),
    (error: { code: string, message: string, reason: string }) =>
      ({ code: error.code, message: error.message, reason: error.reason }),
  )
  const value = (await store.read(operation))?.value
  return { replies, trace, result, value }
}

it('records the Copilot device prompt, pending and slowdown timing, denial and deadline', async () => {
  const rows = [
    await scenario([code, approved]),
    await scenario([code, pending, { error: 'slow_down' }, approved]),
    await scenario([code, { error: 'access_denied' }]),
    await scenario([{ ...code, expires_in: 1 }, pending]),
    await scenario([code, { error: 'expired_token' }]),
    await scenario([{ ...code, verification_uri: 'http://offline.invalid/login/device' }]),
  ]
  expect(rows).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})
