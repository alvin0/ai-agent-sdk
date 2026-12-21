import { expect, it, vi } from 'vitest'
import { withRetry } from '@alvin0/ai-agent-sdk-core'
import { createCoreSpan, snapshotObservationSpan } from '../../packages/core/src/observation/port.ts'
import { copilotAdapter } from '../../packages/provider-copilot/src/adapter.ts'
import { captureCopilotStore } from '../../packages/provider-copilot/src/common/store-capture.ts'

it('captures inherited store methods without probing name, length or unrelated accessors', async () => {
  const calls: object[] = []
  const gets: string[] = []
  class Source {
    location = 'local'
    get unrelated(): never { throw new Error('unexpected read') }
    async write() {}
    async read() { calls.push(this); return undefined }
  }
  Source.prototype.read = new Proxy(Source.prototype.read, {
    get(target, key, receiver) { gets.push(String(key)); return Reflect.get(target, key, receiver) },
  })
  const first = new Source()
  const second = new Source()
  const a = captureCopilotStore(first)
  const b = captureCopilotStore(second)
  first.read = async () => { throw new Error('replaced') }
  if (a.kind !== 'legacy' || b.kind !== 'legacy') throw new Error('unexpected marker')
  const detached = a.store.read
  await b.store.read()
  await detached()
  expect(calls[0]).toBe(second)
  expect(calls[1]).toBe(first)
  expect(gets).toEqual([])
  expect(Object.isFrozen(a)).toBe(true)
  expect(Object.isFrozen(a.store)).toBe(true)
  expect(Object.isFrozen(first)).toBe(false)
})

it('keeps each retry method attached to its original adapter even after another registration', () => {
  const make = (name: string) => {
    const adapter = copilotAdapter({
      authStore: { location: name, read: async () => undefined, write: async () => {} },
      fetch: async () => { throw new Error('unexpected fetch') },
    })
    adapter.providerInfo = id => ({ id, name })
    return withRetry(adapter)
  }
  const first = make('first')
  const method = first.providerInfo
  const second = make('second')
  expect(method('route').name).toBe('first')
  expect(second.providerInfo('route').name).toBe('second')
  expect(Object.keys(first)).not.toContain('providerInfo')
})

it('keeps the original span receiver and method when the shared end entry is reused', () => {
  const make = (runId: string) => ({
    ...createCoreSpan({ runId, name: 'sdk.embedding.batch', monotonicMs: 0, startedAt: 'start' }),
    end: vi.fn(),
  })
  const first = make('one')
  const end = first.end
  const snapshot = snapshotObservationSpan(first)!
  const second = make('two')
  const next = snapshotObservationSpan(second)!
  first.end = vi.fn()
  next.end('success', 'end', 2)
  snapshot.end('success', 'end', 3)
  expect(first.end).not.toHaveBeenCalled()
  expect(end.mock.contexts[0]).toBe(first)
  expect(second.end.mock.contexts[0]).toBe(second)
  expect(end).toHaveBeenCalledExactlyOnceWith('success', 'end', 3)
})

it('checks credential type and length in order before any dispatch', async () => {
  const reads: string[] = []
  const fetch = vi.fn(async () => { throw new Error('unexpected fetch') })
  const adapter = copilotAdapter({
    authStore: {
      location: 'local',
      async read() {
        reads.push('read')
        return {
          version: 1 as const,
          get github() {
            reads.push('github')
            return { get token() { reads.push('value'); return reads.length === 3 ? 'x' : '' } }
          },
        }
      },
      async write() {},
    },
    fetch,
  })
  await expect(adapter.prepareCall('copilot', 'sample')).rejects.toMatchObject({ code: 'MISSING_CREDENTIAL' })
  expect(reads).toEqual(['read', 'github', 'value', 'value'])
  expect(fetch).not.toHaveBeenCalled()
})
