import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core'
import { createCopilotTokenCache, type CopilotCredentialSnapshot } from '../../packages/provider-copilot/src/index.ts'

const recording = new URL('../fixtures/parity/copilot/cache.json', import.meta.url)
const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const snapshot = (label: string, revision: string): CopilotCredentialSnapshot =>
  ({ label, revision, file: { version: 1, github: { token: 'fixture-' + label }, clientId: 'fixture' } })

it('replays exchange admission, shared leases, and cache invalidation', async () => {
  const calls: string[] = []
  const results: number[] = []
  let now = 0
  const cache = createCopilotTokenCache({
    now: () => now,
    marginMs: 100,
    fetch: async (_url, init) => {
      const source = new Headers(init?.headers).get('authorization')?.slice('Bearer fixture-'.length)
      calls.push(source!)
      return Response.json({ token: 'fixture-api-' + calls.length, expires_at: 1000 })
    },
  })
  const operation = { signal: new AbortController().signal, logger }
  const acquire = async (label: string, revision: string) => {
    const api = await cache.acquire(snapshot(label, revision), operation)
    results.push(Number(api.token.slice('fixture-api-'.length)))
    return api
  }
  const [a, b] = await Promise.all([acquire('a', '1'), acquire('a', '1')])
  expect(a).toBe(b)
  expect(await acquire('a', '1')).toBe(a)
  await acquire('a', '2')
  await acquire('b', '1')
  now = 1_000_000
  await acquire('b', '1')
  cache.invalidate()
  await acquire('b', '1')
  const result = { calls, results }
  expect(result).toEqual(JSON.parse(readFileSync(recording, 'utf8')))
})
