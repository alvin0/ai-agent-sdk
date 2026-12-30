import { expect, it } from 'vitest'
import { runCopilotDeviceLogin, type CopilotAuthStore } from '@alvin0/ai-agent-sdk-provider-copilot'

const code = { device_code: 'fixture-device', user_code: 'fixture-user',
  verification_uri: 'https://github.com/login/device', expires_in: 90, interval: 2 }

it('prompts once, observes pending and slow_down, and commits one approved receipt', async () => {
  const log: string[] = []
  let time = 0
  const store: CopilotAuthStore = {
    location: 'memory',
    async read() { log.push('read'); return undefined },
    async write(file) {
      expect(file).toEqual({ version: 1, clientId: 'offline', obtainedAt: '1970-01-01T00:00:09.000Z',
        github: { token: 'fixture-token', scope: 'read:user' } })
      log.push('write')
    },
  }
  const replies = [code, { error: 'authorization_pending' }, { error: 'slow_down' },
    { access_token: 'fixture-token', scope: 'read:user' }]
  const result = await runCopilotDeviceLogin(store, {
    clientId: 'offline',
    async fetch() {
      log.push('send')
      return Response.json(replies.shift())
    },
    timer: {
      now: () => time,
      setTimeout(handler, ms) {
        queueMicrotask(() => { time += ms; handler() })
        return {}
      },
      clearTimeout() {},
    },
  }, {
    onPrompt(value) {
      log.push('prompt-' + String(Object.isFrozen(value)))
      throw Error('notice')
    },
    onPoll(elapsed, interval) {
      log.push(String(elapsed) + '/' + String(interval))
      throw Error('notice')
    },
  })
  expect(log).toEqual(['read', 'send', 'prompt-true', '0/2', 'send', '2000/2', 'send', '9000/7', 'send', 'write'])
  expect(Object.isFrozen(result)).toBe(true)
  expect(result).toEqual({ location: 'memory', scope: 'read:user', login: undefined, accountId: undefined })
})

it('ends at a failing store read with the original reason', async () => {
  const cause = Object.freeze({ failed: true })
  const log: string[] = []
  await expect(runCopilotDeviceLogin({
    location: 'memory',
    async read() { log.push('read'); throw cause },
    async write() { log.push('write') },
  }, { async fetch() { log.push('fetch'); throw Error('unexpected') } })).rejects.toBe(cause)
  expect(log).toEqual(['read'])
})
