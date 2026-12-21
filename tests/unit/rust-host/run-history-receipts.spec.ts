import { expect, it } from 'vitest'
import { createTextMessage } from '../../../packages/core/src/message/message.ts'
import { ModelRegistry } from '@alvin0/ai-agent-sdk-core'
import { History } from '../../../packages/core/src/agent/history/history.ts'
import { captureFirst, initialHistory } from '../../../packages/core/src/internal/rust-host/initial-history.ts'
import { requireRustRuntime } from '../../../packages/core/src/internal/rust-runtime/index.ts'

it('distinguishes unsupported first writes from carrier and packet failures', () => {
  const runtime = requireRustRuntime() as unknown as { RunHistoryHandle: Parameters<typeof captureFirst>[0] }
  const factory = runtime.RunHistoryHandle
  expect(captureFirst(factory, '[{},0,0,{}]') == null).toBe(true)
  expect(() => captureFirst(factory, '[')).toThrow()
  const failure = new Error('carrier fault')
  const history = initialHistory(new History(), {
    limits: {}, first: 1, afterFirst: 2, surface: 'append', generation: 0,
  }, class extends factory { static override captureFirst(): never { throw failure } }, () => { throw new Error('unexpected fallback') })
  expect(() => history.append({ kind: 'user', message: createTextMessage('seed') })).toThrow(failure)
  expect(history.entries()).toEqual([])
})

it('does not coerce opaque limits or invoke their serialization hooks', () => {
  const opaque = { toJSON() { throw new Error('coerced') }, valueOf() { throw new Error('coerced') } }
  for (const limit of [opaque, Symbol(), 1n, '1', true, NaN, -Infinity, Infinity]) {
    expect(() => new History({ maxEntries: limit as number })).toThrow(RangeError)
    expect(() => new ModelRegistry({ maxCatalogModels: limit as number })).toThrow(RangeError)
  }
})

it('continues the Rust ordinal across a detached prefix and multiple capture windows', () => {
  const history = new History()
  for (let i = 0; i < 3; i++) history.append({ kind: 'user', message: createTextMessage(String(i)) })
  const writes = Array.from({ length: 1027 }, (_, i) => ({
    event: { kind: 'user' as const, message: createTextMessage(String(i)) },
  }))
  history.appendBatch(writes)
  expect(history.entries().map(row => row.seq)).toEqual(Array.from({ length: 1030 }, (_, i) => i + 1))
})
