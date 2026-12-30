import { expect, it } from 'vitest'
import type { SdkLogger } from '@alvin0/ai-agent-sdk-core/provider'
import { createCopilotTokenCache, createCopilotEndpointRouter } from '@alvin0/ai-agent-sdk-provider-copilot'

const logger: SdkLogger = { child: () => logger, trace() {}, debug() {}, info() {}, warn() {}, error() {}, fatal() {} }
const operation = () => ({ signal: new AbortController().signal, logger })
const source = (revision: string) => ({
  file: { version: 1 as const, github: { token: 'fixture' }, clientId: 'fixture' }, revision, label: 'offline',
})

it('matches the revision before reading the clock and refreshes on the exact expiry boundary', async () => {
  const calls: string[] = []
  let now = 0
  const expires = 2_100_000_000
  const cache = createCopilotTokenCache({
    marginMs: 10,
    now() { calls.push('clock'); return now },
    async fetch() {
      calls.push('exchange')
      return Response.json({ token: 'fixture-api', expires_at: expires })
    },
  })
  const initial = await cache.acquire(source('1'), operation())
  now = expires * 1000 - 11
  expect(await cache.acquire(source('1'), operation())).toBe(initial)
  const replaced = await cache.acquire(source('2'), operation())
  expect(replaced).not.toBe(initial)
  now++
  expect(await cache.acquire(source('2'), operation())).not.toBe(replaced)
  expect(calls).toEqual(['exchange', 'clock', 'exchange', 'clock', 'exchange'])
})

it('keeps a shared exchange alive after its first waiter aborts and the entry is invalidated', async () => {
  let release!: () => void
  const gate = new Promise<void>(resolve => { release = resolve })
  let start!: () => void
  const ready = new Promise<void>(resolve => { start = resolve })
  let count = 0
  const cache = createCopilotTokenCache({
    now: () => 0,
    async fetch() {
      count++
      start()
      await gate
      return Response.json({ token: 'shared', expires_at: 2_100_000_000 })
    },
  })
  const control = new AbortController()
  const first = cache.acquire(source('one'), { signal: control.signal, logger })
  await ready
  const joined = cache.acquire(source('one'), operation())
  cache.invalidate()
  const reason = Error('cancelled')
  control.abort(reason)
  try { await expect(first).rejects.toBe(reason) } finally { release() }
  const api = await joined
  expect(await cache.acquire(source('one'), operation())).toBe(api)
  expect(count).toBe(1)
})

it('retains endpoint identity and ordering across catalog updates', () => {
  const router = createCopilotEndpointRouter({ prefixes: ['local-'] })
  const initial = router.decide('local-first')
  const model = (id: string) => ({ id, name: id, provider: 'fixture' })
  router.learn([
    { model: model('local-first'), declaredEndpoint: 'chat-completions' },
    { model: model('later'), declaredEndpoint: 'responses' },
  ])
  expect(router.decide('local-first')).toBe(initial)
  const later = router.decide('later')
  expect(later).toMatchObject({ endpoint: 'responses', source: 'catalog' })
  expect(Object.isFrozen(initial)).toBe(true)
  expect(Object.isFrozen(router.snapshot())).toBe(true)
  expect(router.snapshot()).toEqual([initial, later])
})
