import { runBrowserLogin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { expect, it } from 'vitest'
import fixture from '../fixtures/parity/auth-node/loopback.json' with { type: 'json' }

it('replays original TypeScript browser callback responses over loopback HTTP', async () => {
  const abort = new AbortController()
  let resolve!: () => void
  let reject!: (error: unknown) => void
  const operation = new Promise<void>((accept, fail) => { resolve = accept; reject = fail })
  const login = runBrowserLogin({
    location: '<fixture>', read: async () => undefined, write: async () => undefined,
  }, { port: 0, timeoutMs: 2000, signal: abort.signal }, { onPrompt({ url }) {
    const callback = new URL(new URL(url).searchParams.get('redirect_uri')!)
    callback.hostname = '127.0.0.1'
    Promise.resolve().then(async () => {
      for (const row of fixture) {
        const response = await fetch(new URL(row.path, callback), {
          method: row.method,
          ...row.browser ? { headers: { 'sec-fetch-site': 'cross-site' } } : {},
        })
        expect(response.status).toBe(row.status)
        expect(await response.text()).toBe(row.page)
      }
    }).then(resolve, reject)
  } })
  try {
    await Promise.all([
      expect(login).rejects.toMatchObject({ code: 'ABORTED' }),
      operation,
    ])
  } finally {
    abort.abort()
  }
})
