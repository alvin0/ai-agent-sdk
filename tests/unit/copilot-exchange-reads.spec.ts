import { expect, it } from 'vitest'
import { exchangeCopilotToken } from '../../packages/provider-copilot/src/index.ts'

it('performs the two issuer reads, then reads credential, dispatch and body options in order', async () => {
  const trace: string[] = []
  const track = <T extends object>(value: T): T => new Proxy(value, {
    get(target, key, receiver) {
      trace.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  const options = track({
    editorHeaders: track({ editorVersion: 'editor', editorPluginVersion: 'plugin' }),
    requestTimeoutMs: 5000,
    signal: new AbortController().signal,
    fetch: async () => {
      trace.push('dispatch')
      return Response.json({ token: crypto.randomUUID(), expires_at: 2_000_000_000 })
    },
  })
  const result = await exchangeCopilotToken(track({ token: crypto.randomUUID() }), options)
  expect(result.expiresAtMs).toBe(2_000_000_000_000)
  expect(Object.isFrozen(result)).toBe(true)
  expect(trace).toEqual([
    'githubApiBaseUrl', 'githubApiBaseUrl', 'editorHeaders', 'token', 'editorVersion', 'editorPluginVersion',
    'requestTimeoutMs', 'signal', 'signal', 'fetch', 'dispatch', 'token', 'additionalSecrets',
    'maxResponseBytes', 'maxResponseChunks', 'requestTimeoutMs', 'signal', 'signal',
  ])
})
